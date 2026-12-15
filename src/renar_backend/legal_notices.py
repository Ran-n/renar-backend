#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:49.693546
Revised: 2026/12/14 03:43:41.471154

Telling accounts that the legal texts changed: an in-app notification and
an e-mail, in each account's language, to every account created before
the texts' date (``DOCUMENT_DATE``).

Started by hand from the admin panel (routers/admin/legal_notices.py), never
by a deploy. Each account is told once: a ``LegalNotice`` row is written in
the same transaction as its notification, and the e-mail is marked sent
only once Brevo took it. A run that stops half-way, or runs again, picks up
where it was: accounts without a row get one, and rows whose e-mail hasn't
gone (a failure, or an address confirmed since) get it.

- Banned accounts get the e-mail but no in-app notice.
- Accounts asked to be deleted get both.
- Unconfirmed addresses get no e-mail until they are confirmed.

The texts apply to each account ``NOTICE_DAYS`` after it was told (the Terms'
"Changes to these Terms": at least 30 days' notice).
"""

import html
import logging
import threading
from dataclasses import dataclass, field
from datetime import UTC, date, datetime, timedelta

from sqlalchemy import exists, func, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from .legal_notice_texts import PRIVACY_URL, TERMS_URL, format_date, text_for
from .models import LegalNotice, MailStatus, Notification, User, utcnow
from .users import mailer

_log = logging.getLogger(__name__)

DOCUMENT_DATE = date(2026, 11, 23)  # the "Last updated" date of both texts
NOTICE_DAYS = 30
NOTIFICATION_KIND = "legal_update"
BATCH = 200

_running = threading.Lock()
last_outcome = None  # the last run's, for the admin page


@dataclass
class Outcome:
    notified: int = 0  # in-app notices written this run
    recorded: int = 0  # accounts told this run (with or without the in-app notice)
    emailed: int = 0
    email_failed: int = 0
    errors: list[str] = field(default_factory=list)


@dataclass(frozen=True)
class Message:
    subject: str
    title: str
    body: str  # the in-app notification
    text: str  # the e-mail, plain
    html: str  # the e-mail, HTML


def _before() -> datetime:
    return datetime(DOCUMENT_DATE.year, DOCUMENT_DATE.month, DOCUMENT_DATE.day, tzinfo=UTC)


def message(language: str | None, username: str, applies_on: date) -> Message:
    """The notice for one account, in its language."""
    t = text_for(language)
    applies = t["applies"].format(date=format_date(t, applies_on))
    links = t["links"].format(terms=TERMS_URL, privacy=PRIVACY_URL)
    parts = [t["hello"].format(username=username), t["what"], applies, t["disagree"], links, t["signature"]]
    body = f"{applies} {t['disagree']}\n{links}"
    rows = "".join(
        f'<p style="color:#ebdbb2;font-size:15px;line-height:1.5;white-space:pre-line">{html.escape(p)}</p>'
        for p in parts
    )
    page = f'<div style="background:#282828;padding:24px;font-family:Verdana,Arial,sans-serif">{rows}</div>'
    return Message(subject=t["subject"], title=t["title"], body=body, text="\n\n".join(parts), html=page)


def to_tell(db: Session) -> int:
    """Accounts created before the texts' date that weren't told yet."""
    return db.scalar(select(func.count()).select_from(_untold().subquery())) or 0


def _untold():
    told = exists().where(LegalNotice.user_id == User.id, LegalNotice.document_date == DOCUMENT_DATE)
    return select(User).where(User.created_at < _before(), ~told).order_by(User.id)


def emails_due(db: Session) -> int:
    """Accounts told whose e-mail hasn't gone and has a confirmed address."""
    return db.scalar(select(func.count()).select_from(_unmailed().subquery())) or 0


def _unmailed():
    return (
        select(LegalNotice)
        .join(User, User.id == LegalNotice.user_id)
        .where(LegalNotice.document_date == DOCUMENT_DATE, LegalNotice.emailed_at.is_(None), User.email_confirmed)
        .order_by(LegalNotice.user_id)
    )


def _record(db: Session, user: User, today: date, *, outcome: Outcome) -> None:
    """Write one account's row and, unless it is banned, its notification,
    together; a row another run wrote first means it was told already."""
    applies_on = today + timedelta(days=NOTICE_DAYS)
    notify = not user.banned
    stmt = (
        insert(LegalNotice)
        .values(
            user_id=user.id,
            document_date=DOCUMENT_DATE,
            applies_on=applies_on,
            notified_at=utcnow() if notify else None,
            created_at=utcnow(),
        )
        .on_conflict_do_nothing()
        .returning(LegalNotice.user_id)  # psycopg reports no rowcount for ON CONFLICT
    )
    if db.execute(stmt).scalar() is None:
        db.rollback()
        return
    if notify:
        m = message(user.language, user.username, applies_on)
        db.add(Notification(user_id=user.id, kind=NOTIFICATION_KIND, title=m.title, body=m.body))
        outcome.notified += 1
    db.commit()
    outcome.recorded += 1


def _email_one(db: Session, notice: LegalNotice, user: User, *, outcome: Outcome) -> None:
    m = message(user.language, user.username, notice.applies_on)
    status = mailer.deliver(user.email, m.subject, m.html, text=m.text)
    if status != MailStatus.sent:
        db.rollback()
        outcome.email_failed += 1
        _log.warning("legal notice e-mail to user id=%s not sent (%s); next run tries again", user.id, status)
        return
    notice.emailed_at = utcnow()
    db.commit()
    outcome.emailed += 1


def _record_all(db: Session, today: date, outcome: Outcome) -> None:
    last = 0
    while users := list(db.scalars(_untold().where(User.id > last).limit(BATCH))):
        for user in users:
            last = user.id  # never the same account twice in one run, whatever happened to it
            _record(db, user, today, outcome=outcome)


def _email_all(db: Session, outcome: Outcome) -> None:
    last = 0
    while True:
        # one row at a time, locked, so two runs never mail the same account
        row = db.execute(
            _unmailed()
            .add_columns(User)
            .where(LegalNotice.user_id > last)
            .limit(1)
            .with_for_update(skip_locked=True, of=LegalNotice)
        ).first()
        if row is None:
            return
        notice, user = row
        last = user.id
        _email_one(db, notice, user, outcome=outcome)


def _run(db: Session, today: date, outcome: Outcome) -> None:
    """One run, or a note in ``outcome`` that another is already running. A
    crash is noted in ``outcome`` and raised again."""
    if not _running.acquire(blocking=False):
        outcome.errors.append("a send is already running")
        return
    try:
        _record_all(db, today, outcome)
        _email_all(db, outcome)
    except Exception as exc:
        outcome.errors.append(f"the run failed ({type(exc).__name__}); see the server log")
        _log.error("legal notices: the run failed (%s)", type(exc).__name__)
        raise
    finally:
        _running.release()


def send_all(db: Session, today: date | None = None) -> Outcome:
    """Tell every account that wasn't told yet, then send the e-mails that
    are due. One run at a time in this process; returns what it did. Whatever
    the run ends with (done, busy, crashed) becomes ``last_outcome``."""
    outcome = Outcome()
    try:
        _run(db, today or datetime.now(UTC).date(), outcome)
    finally:
        _finish(outcome)
    return outcome


def _finish(outcome: Outcome) -> None:
    global last_outcome
    last_outcome = outcome
    _log.warning(
        "legal notices: %d accounts told (%d in the app), %d e-mails sent, %d failed%s",
        outcome.recorded,
        outcome.notified,
        outcome.emailed,
        outcome.email_failed,
        f"; {'; '.join(outcome.errors)}" if outcome.errors else "",
    )
