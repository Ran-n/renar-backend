#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.185249
Revised: 2026/12/07 16:08:30.437767

Telling accounts that the legal texts changed (legal_notices.py): accounts
from before the texts' date are told once in the app and by e-mail, in their
language; a second run, or one stopped half-way, tells nobody twice; a failed
e-mail is tried again; banned, unconfirmed and leaving accounts get what the
item says; and every language has the whole text.
"""

from datetime import UTC, date, datetime, timedelta

import pytest
from conftest import register

from renar_backend import legal_notice_texts, legal_notices
from renar_backend.database import SessionLocal
from renar_backend.models import LegalNotice, MailStatus, Notification, User
from renar_backend.users import accounts

TODAY = date(2026, 12, 2)
OLD = datetime(2026, 10, 1, tzinfo=UTC)


class Outbox(list):
    """The e-mails sent, as (address, subject, text); addresses in ``fail`` are refused."""

    def __init__(self):
        super().__init__()
        self.fail: set[str] = set()

    def deliver(self, to, subject, html, *, text):
        if to in self.fail:
            return MailStatus.failed
        self.append((to, subject, text))
        return MailStatus.sent


@pytest.fixture
def mail(monkeypatch):
    outbox = Outbox()
    monkeypatch.setattr(legal_notices.mailer, "deliver", outbox.deliver)
    return outbox


def _account(client, name: str, *, created: datetime = OLD, **fields) -> int:
    user_id = register(client, name)["id"]
    with SessionLocal() as db:
        user = db.get(User, user_id)
        user.created_at = created
        for key, value in fields.items():
            setattr(user, key, value)
        db.commit()
    return user_id


def _send():
    with SessionLocal() as db:
        return legal_notices.send_all(db, TODAY)


def _notices(user_id: int) -> list[Notification]:
    with SessionLocal() as db:
        return list(db.query(Notification).filter_by(user_id=user_id, kind=legal_notices.NOTIFICATION_KIND))


def test_old_accounts_are_told_in_the_app_and_by_mail(client, mail):
    old = _account(client, "olda", language="es")
    new = _account(client, "newa", created=datetime(2026, 11, 24, tzinfo=UTC))

    outcome = _send()

    assert (outcome.recorded, outcome.notified, outcome.emailed) == (1, 1, 1)
    [notice] = _notices(old)
    assert notice.title.startswith("Han cambiado") and "https://renar.app/terms/" in notice.body
    assert "1 de enero de 2027" in notice.body  # 30 days after 2 December 2026
    assert mail == [("olda@example.com", legal_notice_texts.ES["subject"], mail[0][2])]
    assert "Hola, olda:" in mail[0][2] and "https://renar.app/privacy/" in mail[0][2]
    assert _notices(new) == []
    with SessionLocal() as db:
        row = db.get(LegalNotice, (old, legal_notices.DOCUMENT_DATE))
        assert row.applies_on == TODAY + timedelta(days=30) and row.emailed_at and row.notified_at


def test_a_second_run_tells_nobody_twice(client, mail):
    user = _account(client, "twice")
    _send()
    outcome = _send()
    assert (outcome.recorded, outcome.emailed) == (0, 0)
    assert len(_notices(user)) == 1 and len(mail) == 1


def test_a_run_stopped_half_way_goes_on_where_it_was(client, mail, monkeypatch):
    first, second = _account(client, "first"), _account(client, "second")
    real = legal_notices._record
    calls = []

    def stop_after_one(db, user, today, *, outcome):
        if calls:
            raise RuntimeError("killed")
        calls.append(user.id)
        real(db, user, today, outcome=outcome)

    monkeypatch.setattr(legal_notices, "_record", stop_after_one)
    with pytest.raises(RuntimeError):
        _send()
    monkeypatch.setattr(legal_notices, "_record", real)

    _send()
    assert len(_notices(first)) == len(_notices(second)) == 1
    assert sorted(to for to, *_ in mail) == ["first@example.com", "second@example.com"]


def test_a_failed_mail_is_tried_again_next_run(client, mail):
    _account(client, "flaky")
    mail.fail.add("flaky@example.com")
    assert _send().email_failed == 1
    with SessionLocal() as db:
        assert legal_notices.emails_due(db) == 1
    mail.fail.clear()
    assert _send().emailed == 1
    with SessionLocal() as db:
        assert legal_notices.emails_due(db) == 0


def test_an_unconfirmed_address_waits_for_confirmation(client, mail):
    user = _account(client, "unconf", email_confirmed=False)
    _send()
    assert len(_notices(user)) == 1 and mail == []
    with SessionLocal() as db:
        db.get(User, user).email_confirmed = True
        db.commit()
    assert _send().emailed == 1


def test_banned_accounts_get_the_mail_but_no_notice(client, mail):
    user = _account(client, "banned", banned=True)
    outcome = _send()
    assert (outcome.recorded, outcome.notified, outcome.emailed) == (1, 0, 1)
    assert _notices(user) == []


def test_accounts_asked_to_be_deleted_get_both(client, mail):
    user = _account(client, "leaving", deletion_requested_at=datetime.now(UTC))
    _send()
    assert len(_notices(user)) == 1 and len(mail) == 1


def test_a_deleted_account_takes_its_row_with_it(client, mail):
    user = _account(client, "gone")
    _send()
    with SessionLocal() as db:
        accounts.delete_account(db.get(User, user), db)
        assert db.query(LegalNotice).count() == 0


def test_two_runs_at_once_dont_both_run(client, mail):
    _account(client, "busy")
    assert legal_notices._running.acquire(blocking=False)
    try:
        assert _send().errors == ["a send is already running"]
    finally:
        legal_notices._running.release()
    assert mail == []


def test_counts_before_and_after(client, mail):
    _account(client, "counted")
    with SessionLocal() as db:
        assert (legal_notices.to_tell(db), legal_notices.emails_due(db)) == (1, 0)
    _send()
    with SessionLocal() as db:
        assert (legal_notices.to_tell(db), legal_notices.emails_due(db)) == (0, 0)


# ---------- the texts ----------


@pytest.mark.parametrize("code", sorted(legal_notice_texts.TEXTS))
def test_every_language_has_the_whole_text(code):
    t = legal_notice_texts.TEXTS[code]
    assert set(t) == set(legal_notice_texts.EN)
    assert len(t["months"]) == 12
    m = legal_notices.message(code, "ana", date(2027, 1, 1))
    assert len(m.title) <= 300 and len(m.body) <= 500  # the notification's columns
    assert legal_notice_texts.TERMS_URL in m.body and legal_notice_texts.PRIVACY_URL in m.text
    assert "ana" in m.text and "<" not in m.text


def test_an_unknown_language_falls_back_to_english():
    assert legal_notice_texts.text_for("xx-YY") is legal_notice_texts.EN
    assert legal_notice_texts.text_for(None) is legal_notice_texts.EN
    assert legal_notice_texts.text_for("pt-BR") is legal_notice_texts.PT


def test_the_mail_escapes_the_username():
    assert "&lt;b&gt;" in legal_notices.message("en", "<b>", TODAY).html


def test_a_row_another_run_wrote_first_is_left_alone(client, mail):
    user_id = _account(client, "raced")
    outcome = legal_notices.Outcome()
    with SessionLocal() as db:
        user = db.get(User, user_id)
        legal_notices._record(db, user, TODAY, outcome=outcome)
        legal_notices._record(db, db.get(User, user_id), TODAY, outcome=outcome)  # the other run's turn
    assert (outcome.recorded, outcome.notified) == (1, 1)
    assert len(_notices(user_id)) == 1
