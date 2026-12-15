#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:24:34.591339
Revised: 2026/12/15 02:21:49.891082

Regression tests for the TV Time import defects: remakes merged by name, a
special already watched or failing, unwatched movies read as specials, rewatch
counts and counters, a TVDB-only title taken over by a TMDB match, list items
whose title collides, and episode-name matching.
"""

from datetime import UTC, datetime

from sqlalchemy.exc import IntegrityError
from test_tvtime_import_gaps import _build_zip, _make_list_row, _objects_str, _patch_tmdb, _run

import renar_backend.users.tvtime_import as imports_mod
from renar_backend.catalog.titles import title_key_of
from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, MediaType, Title, WatchEvent, WatchStatus

_SPECIAL = "Attack on Titan - Wall Sina, Goodbye"


def _seed(user_id: int, media_type: MediaType, title: str, *, tmdb_id=None) -> int:
    """A Title the user already tracks, as an earlier import or the app left it. Returns the entry id."""
    db = SessionLocal()
    try:
        shared = Title(
            media_type=media_type,
            title=title,
            tmdb_id=tmdb_id,
            title_key=None if tmdb_id is not None else title_key_of(title),
        )
        db.add(shared)
        db.flush()
        entry = LibraryEntry(user_id=user_id, title_id=shared.id, status=WatchStatus.watching)
        db.add(entry)
        db.commit()
        return entry.id
    finally:
        db.close()


def _run_ok(user_id: int, zip_bytes: bytes) -> dict:
    """Run the import and assert the run itself did not fail (a failed run keeps its error in the
    progress record, not in the summary). Row errors are in the summary's counters."""
    summary = _run(user_id, zip_bytes)
    assert imports_mod._progress[user_id]["error"] is None
    return summary


def _count(model, **filters) -> int:
    db = SessionLocal()
    try:
        return db.query(model).filter_by(**filters).count()
    finally:
        db.close()


def _movie(name: str, event_type: str = "watch", release: str = "") -> dict:
    return {
        "movie_name": name,
        "type": event_type,
        "runtime": "0",
        "release_date": release,
        "created_at": "2026-01-01 00:00:00",
        "uuid": f"uuid-{name}",
    }


def _episode(show_id: str, season: str, episode: str) -> dict:
    return {"s_id": show_id, "s_no": season, "ep_no": episode, "created_at": "2026-01-02 00:00:00"}


def _stub_tv_special(monkeypatch) -> None:
    """The special's show resolves to TMDB 555, and its episode pool holds the special."""
    monkeypatch.setattr(
        imports_mod,
        "_search_tv",
        lambda name: {"id": 555, "name": "Attack on Titan"} if name == "Attack on Titan" else None,
    )
    monkeypatch.setattr(
        imports_mod, "_show_episode_pool", lambda tmdb_id: [{"season": 0, "episode": 17, "name": "Wall Sina, Goodbye"}]
    )


# ---------------------------------------------------------------------------
# A remake is a different title: a name match only reaches a title with no id
# ---------------------------------------------------------------------------


def test_a_film_remake_with_another_tmdb_id_is_a_new_entry(client, alice, monkeypatch):
    user, _headers = alice
    _seed(user["id"], MediaType.film, "Dune", tmdb_id=2)  # Dune (2021), watched and rated by the user
    _patch_tmdb(monkeypatch, movie_match={"id": 1, "title": "Dune", "release_date": "1984-12-14"})
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie("Dune", release="1984-12-14")]))
    assert summary["movies"] == 1
    assert _count(LibraryEntry, user_id=user["id"]) == 2


def test_a_show_remake_with_another_tmdb_id_is_a_new_entry(client, alice, monkeypatch):
    user, _headers = alice
    _seed(user["id"], MediaType.tv_show, "Dune", tmdb_id=2)
    _patch_tmdb(monkeypatch, show_matches={"300": ({"id": 1, "name": "Dune"}, {})})
    zip_bytes = _build_zip(
        shows=[{"tv_show_id": "300", "tv_show_name": "Dune", "is_favorited": "0"}],
        followed=[{"tv_show_id": "300", "archived": "0"}],
    )
    summary = _run_ok(user["id"], zip_bytes)
    assert summary["shows"] == 1
    assert _count(LibraryEntry, user_id=user["id"]) == 2


def test_an_unwatched_remake_is_not_merged_into_the_old_film(client, alice, monkeypatch):
    user, _headers = alice
    _seed(user["id"], MediaType.film, "Dune", tmdb_id=2)
    _patch_tmdb(monkeypatch, movie_match={"id": 1, "title": "Dune", "release_date": "1984-12-14"})
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie("Dune", event_type="follow")]))
    assert summary["movies"] == 1
    assert _count(LibraryEntry, user_id=user["id"]) == 2


def test_a_tracked_film_the_search_no_longer_finds_is_not_added_twice(client, alice, monkeypatch):
    """A row no catalog matched has no id to tell it apart, so it joins the tracked film of that name."""
    user, _headers = alice
    _seed(user["id"], MediaType.film, "Dune", tmdb_id=2)
    _patch_tmdb(monkeypatch, movie_match=None)
    _run_ok(user["id"], _build_zip(movie_events=[_movie("Dune", release="2021-10-22")]))
    assert _count(LibraryEntry, user_id=user["id"]) == 1


def test_an_entry_without_an_id_still_heals_when_the_name_matches(client, alice, monkeypatch):
    user, _headers = alice
    _seed(user["id"], MediaType.film, "Dune")  # an unmatched earlier import: no tmdb_id, no tvdb_id
    _patch_tmdb(monkeypatch, movie_match={"id": 1, "title": "Dune", "release_date": "1984-12-14"})
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie("Dune", release="1984-12-14")]))
    assert summary["movies"] == 0
    assert _count(LibraryEntry, user_id=user["id"]) == 1


# ---------------------------------------------------------------------------
# Specials: an entry outside this import's shows, a failure, unwatched movies
# ---------------------------------------------------------------------------


def test_a_special_already_watched_on_a_tracked_show_is_not_inserted_again(client, alice, monkeypatch):
    user, _headers = alice
    entry_id = _seed(user["id"], MediaType.tv_show, "Attack on Titan", tmdb_id=555)
    db = SessionLocal()
    try:
        db.add(EpisodeWatch(media_item_id=entry_id, season=0, episode=17, watched_at=datetime.now(UTC)))
        db.commit()
    finally:
        db.close()
    _patch_tmdb(monkeypatch)  # the movie stays unmatched
    _stub_tv_special(monkeypatch)
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie(_SPECIAL)]))
    assert summary["errors"] == 0
    assert _count(EpisodeWatch, media_item_id=entry_id) == 1


def test_a_failed_special_attach_is_a_counted_error_and_the_run_goes_on(client, alice, monkeypatch):
    user, _headers = alice
    _patch_tmdb(monkeypatch)
    _stub_tv_special(monkeypatch)

    def refused(self, found, show_part):
        raise IntegrityError("INSERT", {}, Exception("duplicate key"))

    monkeypatch.setattr(imports_mod._Import, "_special_show_entry", refused)
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie(_SPECIAL), _movie("Solo Film")]))
    assert summary["errors"] == 1
    assert summary["episodes"] == 0
    assert _count(EpisodeWatch) == 0


def test_an_unwatched_movie_is_not_attached_as_a_special(client, alice, monkeypatch):
    user, _headers = alice
    _patch_tmdb(monkeypatch)
    _stub_tv_special(monkeypatch)
    summary = _run_ok(user["id"], _build_zip(movie_events=[_movie(_SPECIAL, event_type="follow")]))
    assert summary["episodes"] == 0
    assert summary["unmatched"] == [_SPECIAL]
    assert _count(EpisodeWatch) == 0


def _run_show_special(user_id: int, *, with_evidence: bool, monkeypatch) -> dict:
    _patch_tmdb(monkeypatch, show_matches={"900": (None, {})})  # the show row resolves to nothing
    _stub_tv_special(monkeypatch)
    episodes = [_episode("900", "1", "1")] if with_evidence else []
    zip_bytes = _build_zip(
        shows=[{"tv_show_id": "900", "tv_show_name": _SPECIAL, "is_favorited": "0"}],
        followed=[{"tv_show_id": "900", "archived": "0"}],
        episode_events=episodes,
    )
    return _run_ok(user_id, zip_bytes)


def test_an_unmatched_show_row_is_a_special_only_with_episode_evidence(client, alice, monkeypatch):
    user, _headers = alice
    summary = _run_show_special(user["id"], with_evidence=False, monkeypatch=monkeypatch)
    assert summary["episodes"] == 0
    assert _SPECIAL in summary["unmatched"]


def test_an_unmatched_show_row_with_episode_watches_attaches_its_special(client, alice, monkeypatch):
    user, _headers = alice
    summary = _run_show_special(user["id"], with_evidence=True, monkeypatch=monkeypatch)
    # the show's own history episode (its row stays an entry) and the special
    assert summary["episodes"] == 2
    assert _SPECIAL not in summary["unmatched"]


# ---------------------------------------------------------------------------
# Rewatches: the count excludes the first watch; the counters see the new rows
# ---------------------------------------------------------------------------


def _rewatch(season: str, episode: str, cpt: str, *, show: str = "Show") -> dict:
    return {
        "episode_id": f"{season}-{episode}",
        "cpt": cpt,
        "created_at": "2026-01-03 00:00:00",
        "updated_at": "2026-01-04 00:00:00",
        "tv_show_name": show,
        "episode_season_number": season,
        "episode_number": episode,
    }


def _import_show_with_episode(user_id: int, monkeypatch, *, rewatches=None) -> dict:
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 100, "name": "Show"}, {})})
    zip_bytes = _build_zip(
        shows=[{"tv_show_id": "100", "tv_show_name": "Show", "is_favorited": "0"}],
        followed=[{"tv_show_id": "100", "archived": "0"}],
        episode_events=[_episode("100", "1", "1")],
        rewatches=rewatches or [],
    )
    return _run_ok(user_id, zip_bytes)


def _entry_of_show(user_id: int) -> LibraryEntry:
    db = SessionLocal()
    try:
        return db.query(LibraryEntry).filter_by(user_id=user_id).one()
    finally:
        db.close()


def test_a_rewatch_count_ignores_the_first_watch(client, alice, monkeypatch):
    user, _headers = alice
    _import_show_with_episode(user["id"], monkeypatch)
    item_id = _entry_of_show(user["id"]).id
    db = SessionLocal()
    try:
        db.add(WatchEvent(media_item_id=item_id, season=1, episode=1, is_initial=True, watched_at=datetime.now(UTC)))
        db.commit()
    finally:
        db.close()
    summary = _import_show_with_episode(user["id"], monkeypatch, rewatches=[_rewatch("1", "1", "1")])
    assert summary["rewatches"] == 1
    assert _count(WatchEvent, media_item_id=item_id, season=1, episode=1, is_initial=None) == 1


def test_a_rewatch_that_adds_an_episode_updates_the_show_counters(client, alice, monkeypatch):
    user, _headers = alice
    _import_show_with_episode(user["id"], monkeypatch)
    summary = _import_show_with_episode(user["id"], monkeypatch, rewatches=[_rewatch("1", "2", "1")])
    assert summary["rewatches"] == 1
    entry = _entry_of_show(user["id"])
    assert entry.episodes_watched == 2
    assert (entry.current_season, entry.current_episode) == (1, 2)


# ---------------------------------------------------------------------------
# A TMDB match takes over a TVDB-only title; a list item that collides is counted
# ---------------------------------------------------------------------------


def test_a_tmdb_match_takes_over_a_tvdb_only_title(client, alice, monkeypatch):
    user, _headers = alice
    db = SessionLocal()
    try:
        db.add(Title(media_type=MediaType.tv_show, title="Old Name", tvdb_id=5555))  # an earlier TVDB-fallback import
        db.commit()
    finally:
        db.close()
    _patch_tmdb(monkeypatch, show_matches={"5555": ({"id": 777, "name": "Show"}, {})})
    zip_bytes = _build_zip(
        shows=[{"tv_show_id": "5555", "tv_show_name": "Show", "is_favorited": "0"}],
        followed=[{"tv_show_id": "5555", "archived": "0"}],
    )
    summary = _run_ok(user["id"], zip_bytes)
    assert summary["errors"] == 0
    assert summary["shows"] == 1
    assert _count(Title, tvdb_id=5555) == 1
    assert _count(Title, tmdb_id=777, tvdb_id=5555) == 1


def test_a_list_item_whose_title_collides_twice_is_a_counted_error(client, alice, monkeypatch):
    user, _headers = alice
    _patch_tmdb(monkeypatch)
    monkeypatch.setattr(imports_mod, "_find_tv_by_tvdb", lambda tvdb_id: {"id": 501, "name": "Some Show"})

    def collides(db, spec):
        raise IntegrityError("INSERT", {}, Exception("duplicate key"))

    monkeypatch.setattr(imports_mod, "find_or_create_title", collides)
    objects = _objects_str({"type": "series", "id": "200", "uuid": "s1"})
    zip_bytes = _build_zip(lists=[_make_list_row(name="Broken", objects=objects)])
    summary = _run_ok(user["id"], zip_bytes)
    assert summary["errors"] == 1
    assert summary["list_items"] == 0


# ---------------------------------------------------------------------------
# Episode names: an exact match beats a containing name; a short name only matches exactly
# ---------------------------------------------------------------------------


def test_an_exact_episode_name_beats_a_name_that_contains_it(client, alice):
    pool = [
        {"season": 1, "episode": 2, "name": "Pilot Season"},
        {"season": 1, "episode": 1, "name": "Pilot"},
    ]
    matched = imports_mod._match_episode_in_pool("Pilot", pool)
    assert matched is not None
    assert matched["episode"] == 1


def test_a_short_name_is_not_contained_in_a_longer_one(client, alice):
    pool = [{"season": 1, "episode": 2, "name": "Pilot Season"}]
    assert imports_mod._match_episode_in_pool("Pilot", pool) is None


def test_a_long_name_is_still_contained_in_a_decorated_one(client, alice):
    score = imports_mod._episode_similarity("Wall Sina, Goodbye 前編", "Lost Girls: Wall Sina, Goodbye (1)")
    assert score == 0.9


def test_an_exact_name_with_a_part_number_beats_its_bare_twin(client, alice):
    pool = [
        {"season": 1, "episode": 1, "name": "Finale (1)"},
        {"season": 1, "episode": 2, "name": "Finale (2)"},
    ]
    assert imports_mod._episode_similarity("Finale (2)", "Finale (2)") == 1.0
    assert imports_mod._episode_similarity("Finale", "Finale (1)") == 0.95
    assert imports_mod._match_episode_in_pool("Finale (2)", pool)["episode"] == 2
