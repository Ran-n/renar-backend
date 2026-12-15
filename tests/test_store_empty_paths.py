#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 12:08:17.374830
Revised: 2026/12/15 12:12:39.653560

The store helpers on their empty or missing paths: a row the caller names that
no longer exists, an entry with no watch, a show with no trackers. Each answers
"nothing" (None, False, an empty set or no change) instead of failing.
"""

from datetime import UTC, datetime
from types import SimpleNamespace

import pytest

from renar_backend.catalog import titles, watch_dates, watch_places
from renar_backend.catalog.watch_dates import Scope
from renar_backend.catalog.watch_places import Placement, WatchNotFound
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType
from renar_backend.social import notifier
from renar_backend.tmdb import tmdb_store
from renar_backend.tvdb import tvdb_store
from renar_backend.wikidata import adaptations

NO_ROW = 2**31 - 1  # an id nothing has
NO_ENTRY = SimpleNamespace(id=NO_ROW)


@pytest.fixture
def db(client):
    with SessionLocal() as session:
        yield session


@pytest.mark.parametrize(
    ("set_place", "detail"),
    [
        (lambda db: watch_places.set_episode_place(db, NO_ENTRY, Scope(1, 1), where=Placement(None)), "Episode not"),
        (lambda db: watch_places.set_film_place(db, NO_ENTRY, where=Placement(None)), "Film not watched"),
        (lambda db: watch_places.set_event_place(db, NO_ENTRY, NO_ROW, where=Placement(None)), "Not found"),
    ],
)
def test_placing_a_watch_that_does_not_exist_is_refused(db, set_place, detail):
    with pytest.raises(WatchNotFound, match=detail):
        set_place(db)


def test_an_entry_with_no_watch_keeps_its_last_watched_stamp(db):
    stamp = datetime(2026, 1, 2, tzinfo=UTC)
    entry = SimpleNamespace(id=NO_ROW, last_watched_at=stamp)
    watch_dates.refresh_last_watched(db, entry)
    assert entry.last_watched_at == stamp


def test_a_tvdb_id_no_title_holds_adopts_nothing(db):
    spec = titles.TitleSpec(MediaType.tv_show, tmdb_id=77, tvdb_id=NO_ROW, title="Unheld")
    assert titles._adopt_tvdb_only_title(db, spec) is None


def test_a_stored_copy_of_a_title_never_kept_is_not_usable(db):
    fetch = tmdb_store.TmdbFetch(kind="details", path=f"/movie/{NO_ROW}")
    assert tmdb_store.stored_copy_is_usable(db, MediaType.film, NO_ROW, fetch=fetch) is False


def test_a_tvdb_series_id_that_is_not_one_fetches_no_episodes():
    assert tvdb_store.fetch_series_episodes("not-a-series") == []


def test_a_show_with_no_trackers_knows_no_one(db):
    aired = notifier._AiredEpisode(show_name="Dark", season=1, number=1, body="S1E1")
    assert notifier._known_for(db, [], aired) == notifier._Known(frozenset(), frozenset())


def test_deferring_the_retry_of_a_title_already_gone_changes_nothing(db):
    adaptations._defer_retry(db, NO_ROW)  # the title cleanup removed it during the refresh
