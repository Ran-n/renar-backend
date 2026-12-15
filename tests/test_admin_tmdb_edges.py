#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 12:59:40.968898
Revised: 2026/12/14 23:42:04.427467

Admin roles, sessions and CLI, the TMDB stores and the TV Time importer: the rarer branches.

The admin role's own answers (callers let admins through before asking), a session
for a malformed or banned account, an authenticator code for an account not
enrolled, the reset-TOTP script, facts and people for a title not flushed yet, a
runtime refreshed in place, and the TV Time race and film-stamp paths.
"""

from datetime import UTC, datetime

import pytest
from _race_helpers import commit_elsewhere
from sqlalchemy import text

import renar_backend.users.tvtime_import as tvtime
from renar_backend import admin_cli
from renar_backend.catalog.titles import normalize_title_key
from renar_backend.database import SessionLocal
from renar_backend.models import (
    AdminRole,
    DateOrigin,
    Episode,
    LibraryEntry,
    MediaType,
    Title,
    User,
    WatchEvent,
    WatchStatus,
)
from renar_backend.routers.admin import _roles
from renar_backend.tmdb import tmdb_episodes
from renar_backend.tmdb.title_facts import sync_title_facts
from renar_backend.tmdb.title_people import sync_title_people
from renar_backend.users import admin_session, authenticator

# ---------------------------------------------------------------------------
# admin roles, sessions, sign-in and CLI
# ---------------------------------------------------------------------------


def test_the_admin_role_may_open_any_route_and_post_any_form():
    assert _roles.may_open(AdminRole.admin, "DELETE", "/anything/{id}")
    assert _roles._form_allowed(AdminRole.admin, "/users/12/ban")


def test_a_session_for_a_malformed_account_id_is_refused():
    with SessionLocal() as db:
        assert admin_session._account_user({"sub": "acct:twelve"}, db) is None


def test_a_session_for_a_banned_account_is_refused(ada):
    with SessionLocal() as db:
        db.get(User, ada["id"]).banned = True
        db.commit()
        assert admin_session._account_user({"sub": f"acct:{ada['id']}"}, db) is None


def test_an_authenticator_code_for_an_account_not_enrolled_is_refused(ada):
    with SessionLocal() as db:
        assert authenticator.check_code(db, ada["id"], "123456") is authenticator.CodeCheck.WRONG


def test_the_reset_totp_script_exits_with_its_status(monkeypatch):
    monkeypatch.setattr(admin_cli, "reset_totp_main", lambda: 0)
    with pytest.raises(SystemExit) as exc:
        admin_cli.reset_totp()
    assert exc.value.code == 0


# ---------------------------------------------------------------------------
# TMDB stores
# ---------------------------------------------------------------------------


def test_facts_for_a_title_not_flushed_yet_store_a_repeated_country_once():
    with SessionLocal() as db:
        title = Title(title="Unflushed", media_type=MediaType.tv_show)
        db.add(title)
        sync_title_facts(db, title, {"origin_country": ["ES", "es"]})
        codes = db.execute(
            text("SELECT country_code FROM title_countries WHERE title_id = :t"), {"t": title.id}
        ).scalars()
        assert list(codes) == ["ES"]
        db.rollback()


def test_people_for_a_title_not_flushed_yet_flush_it_first():
    with SessionLocal() as db:
        title = Title(title="Unflushed", media_type=MediaType.film)
        db.add(title)
        sync_title_people(db, title, {}, credits=None)
        assert title.id is not None
        db.rollback()


def test_a_stored_episode_takes_a_runtime_tmdb_now_gives():
    with SessionLocal() as db:
        title = Title(title="Runtimes", media_type=MediaType.tv_show)
        db.add(title)
        db.flush()
        row = {"season": 1, "episode_number": 1, "name": "Pilot", "air_date": None}
        assert tmdb_episodes.upsert_episodes(db, title.id, [row]) == 1
        assert tmdb_episodes.upsert_episodes(db, title.id, [row | {"runtime_minutes": 50}]) == 0
        assert db.query(Episode).filter_by(title_id=title.id).one().runtime_minutes == 50
        db.rollback()


# ---------------------------------------------------------------------------
# TV Time importer
# ---------------------------------------------------------------------------


def test_a_lost_insert_race_merges_into_the_winner(client):
    (user_id,) = commit_elsewhere(User(username="racer", email="racer@example.com", password_hash="x"))
    (title_id,) = commit_elsewhere(Title(media_type=MediaType.tv_show, tmdb_id=1401, title="Raced"))
    (winner_id,) = commit_elsewhere(LibraryEntry(user_id=user_id, title_id=title_id, status=WatchStatus.want_to_watch))
    request = tvtime._EntryRequest(
        user_id=user_id,
        media_type=MediaType.tv_show,
        tmdb_id=1401,
        title="Raced",
        title_meta={},
        entry_fields={"status": WatchStatus.watching, "is_favorite": True, "rating": None},
        title_key=("tv_show", normalize_title_key("Raced")),
        tmdb_key=("tv_show", 1401),
        existing_map={},
        reconcile=tvtime._reconcile_show_entry,
    )
    assert tvtime._upsert_library_entry(request) == (winner_id, False, True, False, True)
    with SessionLocal() as db:
        winner = db.get(LibraryEntry, winner_id)
        # a show's status is left as the user set it; the favourite is merged
        assert (winner.status, winner.is_favorite) == (WatchStatus.want_to_watch, True)


def test_stamping_a_film_entry_that_is_gone_does_nothing():
    tvtime._stamp_film_watch(2_147_483_647, datetime(2020, 1, 1, tzinfo=UTC), DateOrigin.imported)


def test_a_failed_film_stamp_rolls_back_and_is_raised(client, alice, monkeypatch):
    """The caller (_date_film) logs it and counts the film as a row error."""
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Stamped"}, headers=headers).json()

    def _broken(db, entry):
        raise RuntimeError("database went away")

    monkeypatch.setattr(tvtime, "refresh_last_watched", _broken)
    with pytest.raises(RuntimeError, match="database went away"):
        tvtime._stamp_film_watch(film["id"], datetime(2020, 1, 1, tzinfo=UTC), DateOrigin.imported)
    with SessionLocal() as db:
        assert db.query(WatchEvent).filter_by(media_item_id=film["id"]).count() == 0
