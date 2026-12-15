#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.236018
Revised: 2026/12/14 03:00:18.349443

The admin panel's Legal notices page: counts and a preview in every
language, a send that needs the confirmation box and then runs after the
answer, and the last run's outcome on the page. The migration's downgrade
drops the table cleanly.
"""

import os
import subprocess
import sys
import uuid
from datetime import UTC, datetime
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL, register
from sqlalchemy import create_engine, text

from renar_backend import _test_leftovers, legal_notice_texts, legal_notices
from renar_backend.database import SessionLocal
from renar_backend.models import LegalNotice, MailStatus, User

_ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture
def old_account(client, monkeypatch):
    monkeypatch.setattr(legal_notices.mailer, "deliver", lambda *a, **k: MailStatus.sent)
    monkeypatch.setattr(legal_notices, "last_outcome", None)
    user_id = register(client, "oldie")["id"]
    with SessionLocal() as db:
        db.get(User, user_id).created_at = datetime(2026, 10, 1, tzinfo=UTC)
        db.commit()
    return user_id


def test_the_page_shows_the_counts_and_every_language(client, admin_enabled, old_account):
    page = client.get("/admin/legal-notices", headers=admin_enabled).text
    assert "not\n        told yet: <strong>1</strong>" in page or "told yet: <strong>1</strong>" in page
    for t in legal_notice_texts.TEXTS.values():
        assert t["subject"].replace("&", "&amp;") in page


def test_sending_needs_the_box_ticked(client, admin_enabled, old_account):
    r = client.post("/admin/legal-notices/send", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 422 and "Tick the box" in r.text
    with SessionLocal() as db:
        assert db.query(LegalNotice).count() == 0


def test_a_send_tells_the_accounts_and_shows_the_outcome(client, admin_enabled, old_account):
    r = client.post("/admin/legal-notices/send", data={"confirm": "yes"}, headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303  # TestClient runs the background task before returning
    with SessionLocal() as db:
        assert db.query(LegalNotice).count() == 1
    page = client.get("/admin/legal-notices", headers=admin_enabled).text
    assert "Last run: 1 accounts told (1 in the app), 1 e-mails sent, 0 failed." in page


def test_a_run_already_going_is_named_on_the_page(client, admin_enabled, old_account):
    legal_notices.last_outcome = legal_notices.Outcome(errors=["a send is already running"])
    assert "a send is already running." in client.get("/admin/legal-notices", headers=admin_enabled).text


def _alembic(schema: str, *args: str) -> None:
    url = f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"
    result = subprocess.run(  # fixed argv, no shell
        [sys.executable, "-m", "alembic", *args],
        cwd=_ROOT,
        env={**os.environ, "DATABASE_URL": url},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert result.returncode == 0, result.stderr[-3000:]


@pytest.mark.regression
def test_the_migration_goes_down_and_up_again():
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    with _test_leftovers.owned(_PG_BASE_URL, schema):  # owned before it exists: a sweep can't take it
        engine = create_engine(_PG_BASE_URL)
        exists = text("SELECT to_regclass(:t) IS NOT NULL")
        try:
            with engine.begin() as conn:
                conn.execute(text(f'CREATE SCHEMA "{schema}"'))
            _alembic(schema, "upgrade", "d467456a3a72")
            _alembic(schema, "downgrade", "bdf88cc997c5")
            with engine.connect() as conn:
                assert not conn.execute(exists, {"t": f'"{schema}".legal_notices'}).scalar()
            _alembic(schema, "upgrade", "d467456a3a72")
            with engine.connect() as conn:
                assert conn.execute(exists, {"t": f'"{schema}".legal_notices'}).scalar()
        finally:
            with engine.begin() as conn:
                conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
            engine.dispose()
