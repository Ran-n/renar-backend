#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/22 01:51:02.866780
Revised: 2026/12/14 18:46:30.358133

Records moderation decisions and sends their e-mails.

Every moderation action runs in ``moderation_transaction``: it records one
ModerationDecision per measure (``Ledger.record``), applies the measure, and
commits once, so the decisions, the measure and its removals exist together
or not at all. Only after that commit are the e-mails scheduled as background
tasks (so a slow mail server never blocks the admin page): the statement of
reasons to the affected user, and the outcome to each reporter, one row per
reporter (ModerationDecisionReporter) with its own status. A failed send is
logged by users/mailer.py and its status kept, never dropped; the Decisions
page offers to send what's still due again (resend.py).
"""

import logging
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timedelta

from sqlalchemy.orm import Session

from ..database import SessionLocal
from ..models import (
    CommentReport,
    MailStatus,
    ModerationAction,
    ModerationDecision,
    ModerationDecisionReporter,
    ModerationReason,
    ReviewReport,
    User,
    UserReport,
    utcnow,
)
from ..users import mailer
from .mail import has_reporter_statement, reporter_statement, user_statement
from .reasons import DISMISSAL_ACTIONS

_log = logging.getLogger(__name__)

# The removed text kept on the decision and quoted in the statement.
EXCERPT_CHARS = 300
# How long a decision is kept after its measure ends (privacy policy,
# Retention: "up to 6 months after", the window to contest it).
RETENTION_DAYS = 183

# A claim older than this belongs to a send that never ran (its request
# failed after recording the decision).
SEND_CLAIM_SECONDS = 15 * 60

# Decisions whose e-mails are queued or going out: id -> time of the claim.
# Process-local like the background tasks themselves (one uvicorn worker).
_claims: dict[int, float] = {}
_claims_lock = threading.Lock()

# Measures that last until lifted; every other action ends when it's taken.
LASTING_ACTIONS = frozenset({ModerationAction.account_suspended, ModerationAction.review_rights_withdrawn})


@dataclass(frozen=True)
class Recipient:
    """Where one e-mail goes, read before the account can disappear."""

    user_id: int
    address: str
    language: str
    username: str

    @classmethod
    def of(cls, user: User) -> Recipient:
        return cls(user_id=user.id, address=user.email, language=user.language, username=user.username)


@dataclass(frozen=True)
class Measure:
    """One moderation action, as the admin endpoint saw it."""

    action: ModerationAction
    reason: ModerationReason
    moderator: str
    user: User
    details: str | None = None
    target_id: int | None = None
    content: str | None = None
    reporters: tuple[Recipient, ...] = field(default_factory=tuple)
    new_username: str = ""
    # The name the decision records, for the measure that changes it.
    old_username: str = ""


@dataclass(frozen=True)
class _Scheduled:
    """A recorded decision whose e-mails go out once its transaction commits."""

    decision_id: int
    user: Recipient | None
    new_username: str


def sending(decision_id: int) -> bool:
    """Whether this process is about to send (or sending) the decision's e-mails."""
    claimed = _claims.get(decision_id)
    return claimed is not None and time.monotonic() - claimed < SEND_CLAIM_SECONDS


def claim_send(decision_id: int) -> bool:
    """Reserve the decision's e-mails; False when a send already has them."""
    with _claims_lock:
        if sending(decision_id):
            return False
        _claims[decision_id] = time.monotonic()
        return True


def release_claim(decision_id: int) -> None:
    with _claims_lock:
        _claims.pop(decision_id, None)


def lock_row(db: Session, model, key: int):
    """The row, locked until the transaction ends and read again (never a stale
    copy the caller holds); None when it's gone. A report that inserts a row
    referencing it waits for the lock, then finds it gone."""
    return db.query(model).populate_existing().with_for_update().filter(model.id == key).one_or_none()


def _excerpt(content: str | None) -> str | None:
    if not content:
        return None
    return content if len(content) <= EXCERPT_CHARS else content[: EXCERPT_CHARS - 1] + "…"


def _reporter_rows(measure: Measure) -> list[ModerationDecisionReporter]:
    """One row per reporter told the outcome, pending until its e-mail is sent."""
    if not has_reporter_statement(measure.action):
        return []
    return [
        ModerationDecisionReporter(reporter_id=r.user_id, email_status=MailStatus.pending) for r in measure.reporters
    ]


def _new_decision(measure: Measure) -> ModerationDecision:
    now = utcnow()
    dismissal = measure.action in DISMISSAL_ACTIONS
    return ModerationDecision(
        action=measure.action,
        reason=measure.reason,
        note=(measure.details or "").strip() or None,
        moderator=measure.moderator,
        user_id=measure.user.id,
        username=measure.old_username or measure.user.username,
        new_username=measure.new_username or None,
        target_id=measure.target_id,
        content_excerpt=_excerpt(measure.content),
        from_report=bool(measure.reporters),
        created_at=now,
        measure_ended_at=None if measure.action in LASTING_ACTIONS else now,
        email_status=MailStatus.not_needed if dismissal else MailStatus.pending,
        reporters_notified=0,
        reporters=_reporter_rows(measure),
    )


class Ledger:
    """The decisions one moderation transaction records. ``record`` writes and
    flushes each row (so its id exists); nothing is sent until the transaction
    has committed (see ``moderation_transaction``)."""

    def __init__(self, db: Session) -> None:
        self._db = db
        self._scheduled: list[_Scheduled] = []

    def record(self, measure: Measure) -> ModerationDecision:
        """Add the decision for ``measure``. Call it before deleting the content
        or the account, while the user row still exists: the e-mail's
        addressee is read now."""
        decision = _new_decision(measure)
        self._db.add(decision)
        self._db.flush()
        user = None if measure.action in DISMISSAL_ACTIONS else Recipient.of(measure.user)
        self._scheduled.append(_Scheduled(decision.id, user, measure.new_username))
        return decision

    def schedule(self, background_tasks) -> None:
        """Queue the e-mails of the committed decisions. Called only after the commit."""
        for item in self._scheduled:
            if not claim_send(item.decision_id):
                _log.error("moderation decision id=%s was already being sent: not queued again", item.decision_id)
                continue
            _log.info("moderation decision id=%s recorded", item.decision_id)
            background_tasks.add_task(send_statements, item.decision_id, item.user, new_username=item.new_username)


@contextmanager
def moderation_transaction(db: Session, background_tasks) -> Iterator[Ledger]:
    """Everything one moderation action changes commits together: its decisions
    and the measure. The e-mails are scheduled only after that single commit;
    an error anywhere rolls the whole action back and sends nothing."""
    ledger = Ledger(db)
    try:
        yield ledger
        db.commit()
    except BaseException:
        db.rollback()
        raise
    ledger.schedule(background_tasks)


def record_and_notify(db: Session, measure: Measure, background_tasks) -> ModerationDecision:
    """One measure in its own transaction: record its decision, commit, then
    schedule its e-mails. Multi-step actions use ``moderation_transaction``."""
    with moderation_transaction(db, background_tasks) as ledger:
        return ledger.record(measure)


def send_statements(decision_id: int, user: Recipient | None, *, new_username: str = "") -> None:
    """Send the decision's e-mails that are still due and store each result on
    its row: the user's statement (unless already sent), then one per reporter
    not yet sent. The claim ends either way, so a send that crashed can be
    started again."""
    try:
        with SessionLocal() as db:
            decision = db.get(ModerationDecision, decision_id)
            if decision is None:
                _log.warning("moderation decision id=%s is gone: nothing to send", decision_id)
                return
            if user is not None and decision.email_status is not MailStatus.sent:
                mail = user_statement(decision, user.language, new_username)
                decision.email_status = mailer.deliver(user.address, mail.subject, html=mail.html, text=mail.text)
                db.commit()
            _send_reporters(db, decision)
    finally:
        release_claim(decision_id)


def _send_reporters(db: Session, decision: ModerationDecision) -> None:
    """Send each reporter's outcome that isn't sent yet, each committed on its own
    so a crash keeps the ones already sent. A failure on one reporter is logged
    and the rest still get theirs; the failed one stays due for a resend."""
    decision_id = decision.id
    for row in [r for r in decision.reporters if r.email_status is not MailStatus.sent]:
        try:
            _send_reporter(db, decision, row)
        except Exception:
            db.rollback()
            _log.exception("moderation decision id=%s: telling one reporter failed; the others go on", decision_id)


def _send_reporter(db: Session, decision: ModerationDecision, row: ModerationDecisionReporter) -> None:
    reporter = row.reporter
    if reporter is None:
        _log.info("moderation decision id=%s: a reporter's account is gone; nothing to tell", decision.id)
        return
    row.email_status = _notify_reporter(decision, reporter)
    decision.reporters_notified = sum(1 for r in decision.reporters if r.email_status is MailStatus.sent)
    db.commit()


def _notify_reporter(decision: ModerationDecision, reporter: User) -> MailStatus:
    mail = reporter_statement(decision, reporter.language, reporter.username)
    return mailer.deliver(reporter.email, mail.subject, html=mail.html, text=mail.text)


def end_measure(db: Session, user_id: int, action: ModerationAction) -> int:
    """Mark the user's open ``action`` decisions as ended (the suspension or
    the withdrawn review rights were lifted), which starts their 6-month
    retention. Returns how many were ended; the caller commits."""
    return (
        db.query(ModerationDecision)
        .filter(
            ModerationDecision.user_id == user_id,
            ModerationDecision.action == action,
            ModerationDecision.measure_ended_at.is_(None),
        )
        .update({ModerationDecision.measure_ended_at: utcnow()}, synchronize_session=False)
    )


def purge_expired_decisions(db: Session, now: datetime) -> int:
    """Delete decisions whose measure ended more than RETENTION_DAYS ago."""
    cutoff = now - timedelta(days=RETENTION_DAYS)
    count = (
        db.query(ModerationDecision)
        .filter(ModerationDecision.measure_ended_at < cutoff)
        .delete(synchronize_session=False)
    )
    db.commit()
    return count


def _reporters(db: Session, reporter_column, target_column, *, target_id: int) -> tuple[Recipient, ...]:
    users = db.query(User).filter(User.id.in_(db.query(reporter_column).filter(target_column == target_id))).all()
    return tuple(Recipient.of(u) for u in sorted(users, key=lambda u: u.id))


def comment_reporters(db: Session, comment_id: int) -> tuple[Recipient, ...]:
    return _reporters(db, CommentReport.user_id, CommentReport.comment_id, target_id=comment_id)


def review_reporters(db: Session, review_id: int) -> tuple[Recipient, ...]:
    return _reporters(db, ReviewReport.reporter_id, ReviewReport.review_id, target_id=review_id)


def profile_reporters(db: Session, user_id: int) -> tuple[Recipient, ...]:
    return _reporters(db, UserReport.reporter_id, UserReport.reported_user_id, target_id=user_id)
