#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 02:55:57.803852
Revised: 2026/12/26 03:30:41.002594

A TV Time file and a number another title already holds (catalog/title_claims.py):
the importer's own things move to that title and nothing else does, so no import
merges two titles for everybody. Also which TheTVDB numbers an import stores: only
those TMDB's /find or TheTVDB's own names vouch for, never one the row's name
alone paired with a series.
"""

import threading
import time
from datetime import timedelta

import pytest
from _race_helpers import commit_elsewhere, hide_selects
from _waits import PATIENCE_S
from sqlalchemy import event, text
from sqlalchemy.orm import Session
from test_tvtime_import_gaps import _build_zip, _run
from test_tvtime_shared_titles import _ROW, _TMDB, MATCHES, _add, _import, _own_things, _title, _titles_of, _track

import renar_backend.users.tvtime_import as tvtime
from renar_backend.badge_models import UserBadge
from renar_backend.catalog import title_claims
from renar_backend.catalog.title_claims import numbered_for_importer
from renar_backend.catalog.title_gc import purge_unreferenced_titles
from renar_backend.catalog.title_merge import move_own_rows
from renar_backend.catalog.titles import TitleSpec, find_or_create_title, lock_for_reference
from renar_backend.database import SessionLocal
from renar_backend.models import (
    Episode,
    EpisodeWatch,
    LibraryEntry,
    ListItem,
    MediaType,
    Review,
    Title,
    TitleRedirect,
    utcnow,
)

pytestmark = pytest.mark.regression


def _ids(title_id: int) -> tuple[int | None, int | None]:
    with SessionLocal() as db:
        title = db.get(Title, title_id)
        return title.tmdb_id, title.tvdb_id


def _redirects() -> int:
    with SessionLocal() as db:
        return db.query(TitleRedirect).count()


def _episodes(title_id: int) -> list[str]:
    with SessionLocal() as db:
        return [e.name for e in db.query(Episode).filter_by(title_id=title_id).order_by(Episode.season)]


# ---------- the number is another title's ----------


def test_an_import_never_merges_its_title_into_the_one_that_holds_the_number(client, alice, bob, monkeypatch):
    """First a series only TheTVDB knows, under a made-up name, then the same id called as a famous one."""
    famous, planted = _title("Breaking Bad", tmdb_id=555), _title("Nonsense", tvdb_id=100)
    _track(famous, bob)
    _track(planted, alice)
    _add(
        Episode(title_id=famous, season=1, episode_number=1, name="Pilot"),
        Episode(title_id=planted, season=9, episode_number=9, name="Planted"),
    )

    _import(alice, monkeypatch, _TMDB)

    assert _ids(famous) == (555, None) and _episodes(famous) == ["Pilot"]
    assert _ids(planted) == (None, 100) and _episodes(planted) == ["Planted"]
    assert _redirects() == 0
    assert [title.id for title in _titles_of(alice)] == [title.id for title in _titles_of(bob)] == [famous]


@MATCHES
def test_a_title_without_a_number_is_not_merged_either(client, alice, monkeypatch, matches):
    holder = _title("Another Series", **({"tmdb_id": 555} if matches is _TMDB else {"tvdb_id": 100}))
    own = _title()
    _track(own, alice)

    _import(alice, monkeypatch, matches)

    assert _redirects() == 0 and _ids(own) == (None, None)
    assert [title.id for title in _titles_of(alice)] == [holder]


def test_watches_move_with_the_entry_also_those_of_episodes_the_title_lacks(client, alice, monkeypatch):
    famous, own = _title("Breaking Bad", tmdb_id=555), _title("Nonsense", tvdb_id=100)
    _track(own, alice)
    _add(Episode(title_id=famous, season=1, episode_number=1, name="Pilot"))
    with SessionLocal() as db:
        entry = db.query(LibraryEntry).one()
        entry.notes = "my note"
        entry_id = entry.id
        db.add_all(EpisodeWatch(media_item_id=entry_id, season=s, episode=e, rating=80) for s, e in ((1, 1), (9, 9)))
        db.commit()

    _import(alice, monkeypatch, _TMDB)

    with SessionLocal() as db:
        entry = db.query(LibraryEntry).one()
        assert (entry.id, entry.title_id, entry.notes) == (entry_id, famous, "my note")
        assert {(w.season, w.episode) for w in db.query(EpisodeWatch)} == {(1, 1), (9, 9)}
        purge_unreferenced_titles(db, now=utcnow() + timedelta(days=365))
        db.commit()
        assert [title.id for title in db.query(Title)] == [famous]  # nothing of the entry's holds the old title


def test_of_two_entries_the_one_on_the_numbered_title_stays_with_its_watches(client, alice):
    famous, own = _title("Breaking Bad", tmdb_id=555), _title("Nonsense", tvdb_id=100)
    _track(famous, alice)
    _track(own, alice)
    with SessionLocal() as db:
        entries = {entry.title_id: entry.id for entry in db.query(LibraryEntry)}
        db.add_all(EpisodeWatch(media_item_id=entries[t], season=1, episode=e) for t, e in ((famous, 1), (own, 2)))
        db.commit()
        move_own_rows(db, alice[0]["id"], source=db.get(Title, own), target=db.get(Title, famous))
        db.commit()
        assert [(entry.id, entry.title_id) for entry in db.query(LibraryEntry)] == [(entries[famous], famous)]
        assert [(w.season, w.episode) for w in db.query(EpisodeWatch)] == [(1, 1)]


@MATCHES
def test_a_number_taken_between_the_check_and_the_write_moves_the_importer_too(client, alice, monkeypatch, matches):
    own = _title()
    _track(own, alice)
    number = {"tmdb_id": 555} if matches is _TMDB else {"tvdb_id": 100}
    holder: list[int] = []

    def taken_meanwhile(*_args) -> bool:
        holder.extend(commit_elsewhere(Title(media_type=MediaType.tv_show, title="Taken", **number)))
        return False

    monkeypatch.setattr(title_claims, "used_by_others", taken_meanwhile)
    with SessionLocal() as db:
        spec = TitleSpec(MediaType.tv_show, title="Another Series", **number)
        assert numbered_for_importer(db, db.get(Title, own), spec, user_id=alice[0]["id"]).id == holder[0]
        db.commit()

    assert _redirects() == 0 and _ids(own) == (None, None)
    assert [title.id for title in _titles_of(alice)] == holder


def test_a_tvdb_title_is_not_merged_when_its_tmdb_number_is_taken_meanwhile(client):
    famous, tvdb_only = _title("Breaking Bad", tmdb_id=555), _title("Nonsense", tvdb_id=100)
    with SessionLocal() as db:
        hide_selects(db, Title, times=2)  # neither the first look nor the one after the insert sees it
        found = find_or_create_title(db, TitleSpec(MediaType.tv_show, tmdb_id=555, title="Famous", tvdb_id=100))
        assert found.id == famous
        db.commit()
    assert _redirects() == 0 and _ids(tvdb_only) == (None, 100)


def test_a_number_beside_another_titles_tvdb_number_is_stored_without_it(client, alice, bob, monkeypatch):
    """TMDB lists the TVDB id under one series and stored it under another: the row still lands."""
    other = _title("Other Series", tmdb_id=999, tvdb_id=100)
    _track(other, bob)

    for _ in range(2):
        _import(alice, monkeypatch, _TMDB)

    assert _ids(other) == (999, 100)
    assert [(title.tmdb_id, title.tvdb_id) for title in _titles_of(alice)] == [(555, None)]


# ---------- which TVDB numbers are stored ----------

_FOUND = {"id": 555, "name": "Dark"}


def _answers(monkeypatch, **found_by) -> None:
    """How TMDB finds the row: ``find`` (by its TVDB id), ``tvdb_names`` or its own ``name``."""
    monkeypatch.setattr(tvtime, "_find_tv_by_tvdb", lambda tvdb_id: found_by.get("find"))
    monkeypatch.setattr(tvtime, "_find_tv_via_tvdb_fallback", lambda tvdb_id: found_by.get("tvdb_names"))
    monkeypatch.setattr(tvtime, "_search_tv", lambda name: found_by.get("name"))
    monkeypatch.setattr(tvtime, "_tmdb_show_details", lambda tmdb_id: {})
    monkeypatch.setattr(tvtime, "_tvdb_fallback_summary", lambda tvdb_id: None)


def _import_row(user, monkeypatch, row: dict = _ROW, **found_by) -> list[tuple]:
    _answers(monkeypatch, **found_by)
    assert _run(user[0]["id"], _build_zip(shows=[row]))["errors"] == 0
    return [(title.tmdb_id, title.tvdb_id) for title in _titles_of(user)]


@pytest.mark.parametrize(("found_by", "tvdb_id"), [("find", 100), ("tvdb_names", 100), ("name", None)])
def test_the_tvdb_number_is_stored_only_when_it_led_to_the_match(client, alice, monkeypatch, found_by, tvdb_id):
    for _ in range(2):  # a re-import finds the same title and doubles nothing
        assert _import_row(alice, monkeypatch, **{found_by: _FOUND}) == [(555, tvdb_id)]
    with SessionLocal() as db:
        assert db.query(Title).count() == 1


def test_a_re_import_finds_the_title_while_tmdb_is_down(client, alice, monkeypatch):
    _import_row(alice, monkeypatch, name=_FOUND)
    assert _import_row(alice, monkeypatch) == [(555, None)]


def test_another_series_of_the_name_is_not_taken_for_it_while_tmdb_is_down(client, alice, monkeypatch):
    _import_row(alice, monkeypatch, find=_FOUND)
    remake = {**_ROW, "tv_show_id": "200"}
    assert sorted(_import_row(alice, monkeypatch, remake), key=str) == [(555, 100), (None, 200)]


def test_a_name_does_not_pair_a_tvdb_title_with_its_match(client, alice, monkeypatch):
    """The entry is reached by the row's TVDB id, the TMDB number only by the row's name."""
    own = _title("Real Series", tvdb_id=100)
    _track(own, alice)

    for _ in range(2):
        assert _import_row(alice, monkeypatch, name=_FOUND) == [(555, None)]

    assert _ids(own) == (None, 100)


# ---------- somebody adding the title meanwhile ----------


def _wait_until_blocked_by(holder: Session) -> None:
    waiting = text("SELECT 1 FROM pg_stat_activity WHERE :holder = ANY(pg_blocking_pids(pid))").bindparams(
        holder=holder.scalar(text("SELECT pg_backend_pid()"))
    )
    deadline = time.monotonic() + PATIENCE_S
    with SessionLocal() as db:
        while db.execute(waiting).first() is None:
            db.rollback()  # the activity view is one snapshot per transaction
            assert time.monotonic() < deadline, "nothing waited"
            time.sleep(0.02)


def _in_a_thread(work) -> tuple[threading.Thread, list]:
    result: list = []
    worker = threading.Thread(target=lambda: result.append(work()), daemon=True)
    worker.start()
    return worker, result


def test_an_import_numbering_a_title_sees_somebody_adding_it(client, alice, bob):
    shared = _title()
    _track(shared, alice)

    def number() -> int:
        with SessionLocal() as db:
            spec = TitleSpec(MediaType.tv_show, tmdb_id=555, title="Another Series")
            title_id = numbered_for_importer(db, db.get(Title, shared), spec, user_id=alice[0]["id"]).id
            db.commit()
            return title_id

    with SessionLocal() as adding:
        lock_for_reference(adding, adding.get(Title, shared))
        adding.add(LibraryEntry(user_id=bob[0]["id"], title_id=shared))
        adding.flush()
        worker, result = _in_a_thread(number)
        _wait_until_blocked_by(adding)
        adding.commit()
    worker.join(PATIENCE_S)

    assert result and result[0] != shared
    assert _ids(shared) == (None, None)
    assert [title.id for title in _titles_of(bob)] == [shared]


def test_somebody_adding_a_name_an_import_is_numbering_gets_that_name(client, alice, bob):
    shared = _title()
    _track(shared, alice)

    def add() -> int:
        with SessionLocal() as db:
            title = find_or_create_title(db, TitleSpec(MediaType.tv_show, title="Dark"))
            db.add(LibraryEntry(user_id=bob[0]["id"], title_id=title.id))
            db.commit()
            return title.id

    with SessionLocal() as numbering:
        spec = TitleSpec(MediaType.tv_show, tmdb_id=555, title="Another Series")
        numbered_for_importer(numbering, numbering.get(Title, shared), spec, user_id=alice[0]["id"])
        worker, _result = _in_a_thread(add)
        _wait_until_blocked_by(numbering)
        numbering.commit()
    worker.join(PATIENCE_S)

    assert [(title.title, title.tmdb_id) for title in _titles_of(bob)] == [("Dark", None)]


# ---------- moving one account's things ----------


def test_moving_to_the_same_title_changes_nothing(client, alice):
    title_id = _title()
    _track(title_id, alice)
    with SessionLocal() as db:
        title = db.get(Title, title_id)
        move_own_rows(db, alice[0]["id"], source=title, target=title)
        db.commit()
    assert [title.id for title in _titles_of(alice)] == [title_id]


def test_moving_ones_things_reads_nobody_elses(client, alice, bob):
    source, target = _title(), _title("Another Series", tmdb_id=555)
    _own_things(alice[0]["id"], source)
    _own_things(bob[0]["id"], target)
    read: list[int] = []

    def note(row, _context) -> None:
        read.append(row.list.user_id if isinstance(row, ListItem) else row.user_id)

    models = (Review, ListItem, UserBadge)
    for model in models:
        event.listen(model, "load", note)
    try:
        with SessionLocal() as db:
            move_own_rows(db, alice[0]["id"], source=db.get(Title, source), target=db.get(Title, target))
            db.commit()
    finally:
        for model in models:
            event.remove(model, "load", note)
    assert read == [alice[0]["id"]] * 3
