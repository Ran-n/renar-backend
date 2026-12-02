#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/19 19:11:30.977386
Revised: 2026/12/01 10:28:35.947666

merge_titles folds a duplicate, still-unmatched Title into the Title that
already holds the tmdb_id/tvdb_id it was about to claim (see
catalog/titles.py's backfill_title_tmdb_id/backfill_title_tvdb_id and
TODO.md's "unmergeable Title row" entry). test_unmatched_title_retry.py
covers the end-to-end retry path that triggers a merge; this file exercises
merge_titles directly against every table it touches, including the
per-table collision rules a same-tmdb_id race can produce.
"""

from typing import NamedTuple

import pytest
from sqlalchemy import inspect

from renar_backend.catalog.titles import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.media.image_service import image_row_for
from renar_backend.media.storage import image_path
from renar_backend.models import (
    Comment,
    Episode,
    EpisodeCustomStill,
    EpisodeRatingAggregate,
    EpisodeWatch,
    Image,
    LibraryEntry,
    List,
    ListItem,
    MediaType,
    Review,
    ReviewLike,
    Title,
    TmdbCache,
    User,
    WatchStatus,
)

pytestmark = pytest.mark.regression


def _make_titles(db, **loser_overrides):
    winner = Title(media_type=MediaType.film, tmdb_id=949, title="Heat", title_key=None)
    loser = Title(media_type=MediaType.film, tmdb_id=None, title="Heat (raw import name)", title_key="heat-raw")
    for k, v in loser_overrides.items():
        setattr(loser, k, v)
    db.add_all([winner, loser])
    db.flush()
    return winner, loser


def test_merge_moves_a_solo_library_entry_and_updates_rating_totals(client, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        entry = LibraryEntry(user_id=user["id"], title_id=loser.id, status=WatchStatus.completed, rating=80)
        db.add(entry)
        db.flush()

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        db.refresh(entry)
        db.refresh(winner)  # the totals are the triggers' work
        assert entry.title_id == winner.id
        assert winner.rating_sum == 80
        assert winner.rating_count == 1
        assert inspect(loser).deleted
    finally:
        db.rollback()
        db.close()


def test_merge_drops_the_duplicate_entry_when_the_same_user_tracks_both(client, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        kept = LibraryEntry(user_id=user["id"], title_id=winner.id, status=WatchStatus.completed, rating=90)
        dropped = LibraryEntry(user_id=user["id"], title_id=loser.id, status=WatchStatus.want_to_watch, rating=50)
        db.add_all([kept, dropped])
        db.flush()
        dropped_id = dropped.id
        db.refresh(winner)  # picks up rating_sum/count from the insert trigger

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        assert db.get(LibraryEntry, dropped_id) is None
        db.refresh(kept)
        db.refresh(winner)
        assert kept.title_id == winner.id
        # dropped entry's rating must NOT be folded in: winner keeps its own
        assert winner.rating_sum == 90
        assert winner.rating_count == 1
    finally:
        db.rollback()
        db.close()


def test_merge_episodes_winner_wins_on_collision_moves_the_rest(client):
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        # colliding episode: winner's own synced copy must survive
        db.add(Episode(title_id=winner.id, season=1, episode_number=1, name="Winner's Copy"))
        db.add(Episode(title_id=loser.id, season=1, episode_number=1, name="Loser's Copy"))
        # non-colliding episode: must move over intact
        moved = Episode(title_id=loser.id, season=1, episode_number=2, name="Only On Loser")
        db.add(moved)
        db.flush()
        moved_id = moved.id

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        remaining = db.query(Episode).filter(Episode.title_id == winner.id).all()
        by_key = {(e.season, e.episode_number): e.name for e in remaining}
        assert by_key[(1, 1)] == "Winner's Copy"
        assert by_key[(1, 2)] == "Only On Loser"
        assert db.get(Episode, moved_id).title_id == winner.id
    finally:
        db.rollback()
        db.close()


def test_merge_takes_the_losers_episode_runtime_only_where_the_winner_has_none(client):
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        db.add(Episode(title_id=winner.id, season=1, episode_number=1, name="Winner", runtime_minutes=50))
        db.add(Episode(title_id=loser.id, season=1, episode_number=1, name="Loser", runtime_minutes=61))
        db.add(Episode(title_id=winner.id, season=1, episode_number=2, name="Winner unknown"))
        db.add(Episode(title_id=loser.id, season=1, episode_number=2, name="Loser known", runtime_minutes=38))
        db.flush()

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        runtimes = {
            e.episode_number: e.runtime_minutes for e in db.query(Episode).filter(Episode.title_id == winner.id)
        }
        assert runtimes == {1: 50, 2: 38}
    finally:
        db.rollback()
        db.close()


class _Placement(NamedTuple):
    user_id: int
    title_id: int
    episode: int = 1


def _rated_episode(db, placement: _Placement, rating: int) -> LibraryEntry:
    entry = LibraryEntry(user_id=placement.user_id, title_id=placement.title_id, status=WatchStatus.watching)
    db.add(entry)
    db.flush()
    db.add(EpisodeWatch(media_item_id=entry.id, season=1, episode=placement.episode, rating=rating))
    db.flush()
    return entry


def _aggregates(db, title_id: int) -> dict[int, tuple[int, int]]:
    rows = db.query(EpisodeRatingAggregate).filter(EpisodeRatingAggregate.title_id == title_id).populate_existing()
    return {r.episode: (r.rating_sum, r.rating_count) for r in rows}


def test_merge_moves_episode_ratings_into_the_winners_aggregates(client, alice, bob):
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        _rated_episode(db, _Placement(alice[0]["id"], winner.id), 100)
        moved = _rated_episode(db, _Placement(bob[0]["id"], loser.id), 70)
        db.add(EpisodeWatch(media_item_id=moved.id, season=1, episode=2, rating=40))
        db.add(EpisodeWatch(media_item_id=moved.id, season=1, episode=3))  # unrated
        db.flush()

        merge_titles(db, loser=loser, winner=winner)

        assert _aggregates(db, winner.id) == {1: (170, 2), 2: (40, 1)}
    finally:
        db.rollback()
        db.close()


def test_merge_drops_a_duplicate_entrys_episode_ratings(client, alice):
    """The same user rated the episode under both titles: only the kept
    entry's rating counts."""
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        _rated_episode(db, _Placement(alice[0]["id"], winner.id), 90)
        _rated_episode(db, _Placement(alice[0]["id"], loser.id), 10)

        merge_titles(db, loser=loser, winner=winner)

        assert _aggregates(db, winner.id) == {1: (90, 1)}
    finally:
        db.rollback()
        db.close()


def test_merge_recounts_watch_minutes_with_the_winners_runtime(client, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db, runtime_minutes=90)
        winner.runtime_minutes = 200
        db.add(LibraryEntry(user_id=user["id"], title_id=loser.id, status=WatchStatus.completed))
        db.flush()

        merge_titles(db, loser=loser, winner=winner)

        assert db.get(User, user["id"], populate_existing=True).total_watch_minutes == 200
    finally:
        db.rollback()
        db.close()


def _list_with(db, user_id: int, *titles: Title) -> List:
    lst = List(user_id=user_id, name="Best")
    lst.items = [ListItem(title_id=t.id, position=i) for i, t in enumerate(titles)]
    db.add(lst)
    db.flush()
    return lst


def test_merge_repoints_list_items_and_keeps_one_per_list(client, alice):
    """List items and reviews weren't repointed, so deleting the loser hit
    their foreign keys and the merge failed for good."""
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        only_loser = _list_with(db, user["id"], loser)
        both = _list_with(db, user["id"], winner, loser)

        merge_titles(db, loser=loser, winner=winner)

        assert inspect(loser).deleted
        for lst in (only_loser, both):
            items = db.query(ListItem).filter(ListItem.list_id == lst.id).all()
            assert [i.title_id for i in items] == [winner.id]
    finally:
        db.rollback()
        db.close()


def test_merge_repoints_reviews_and_keeps_the_winners(client, alice, bob):
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        moved = Review(user_id=alice[0]["id"], title_id=loser.id, text="moved", rating=80)
        kept = Review(user_id=bob[0]["id"], title_id=winner.id, text="kept", rating=70)
        dropped = Review(user_id=bob[0]["id"], title_id=loser.id, text="dropped", rating=10)
        dropped.likes = [ReviewLike(user_id=alice[0]["id"])]
        db.add_all([moved, kept, dropped])
        db.flush()

        merge_titles(db, loser=loser, winner=winner)

        assert {r.text for r in db.query(Review).filter(Review.title_id == winner.id)} == {"moved", "kept"}
        assert db.query(Review).count() == 2
    finally:
        db.rollback()
        db.close()


def test_merge_collects_the_dropped_entrys_images_once_committed(client, alice):
    """Inside a savepoint (how the backfill calls it), the file must outlive
    the savepoint's release: only the final commit makes the delete real."""
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        image = image_row_for(b"poster of the dropped entry", db)
        still = image_row_for(b"still of the dropped entry", db)
        dropped = LibraryEntry(user_id=user["id"], title_id=loser.id, custom_poster_image_id=image.id)
        dropped.episode_custom_stills = [EpisodeCustomStill(season=1, episode=1, still_image_id=still.id)]
        db.add_all([LibraryEntry(user_id=user["id"], title_id=winner.id), dropped])
        db.commit()
        paths = [image_path(image.hash), image_path(still.hash)]

        with db.begin_nested():
            merge_titles(db, loser=loser, winner=winner)
        assert all(p.is_file() for p in paths)
        db.commit()

        assert not any(p.exists() for p in paths)
        assert db.query(Image).count() == 0
    finally:
        db.close()


def test_merge_reassigns_comments(client, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        comment = Comment(user_id=user["id"], title_id=loser.id, text="Great film")
        db.add(comment)
        db.flush()
        comment_id = comment.id

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        assert db.get(Comment, comment_id).title_id == winner.id
    finally:
        db.rollback()
        db.close()


def test_merge_unions_genres_and_fills_metadata_gaps(client):
    from renar_backend.catalog.titles import resolve_genres

    db = SessionLocal()
    try:
        winner, loser = _make_titles(db, poster_url="/loser-poster.jpg", runtime_minutes=170)
        winner.runtime_minutes = 120  # winner already has its own: must survive the merge
        winner.genre_rows = resolve_genres(db, ["Crime"])
        loser.genre_rows = resolve_genres(db, ["Crime", "Drama"])
        db.flush()

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        db.refresh(winner)
        assert sorted(winner.genres) == ["Crime", "Drama"]
        assert winner.poster_url == "/loser-poster.jpg"  # winner had none: gap filled
        assert winner.runtime_minutes == 120  # winner already had its own: not overwritten
    finally:
        db.rollback()
        db.close()


def test_merge_drops_the_duplicate_tmdb_cache_entry_on_collision(client):
    db = SessionLocal()
    try:
        winner, loser = _make_titles(db)
        db.add(TmdbCache(title_id=winner.id, kind="details", season=-1, language="en", payload={"from": "winner"}))
        db.add(TmdbCache(title_id=loser.id, kind="details", season=-1, language="en", payload={"from": "loser"}))
        moved = TmdbCache(title_id=loser.id, kind="credits", season=-1, language="en", payload={})
        db.add(moved)
        db.flush()
        moved_id = moved.id

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        remaining = db.query(TmdbCache).filter(TmdbCache.title_id == winner.id).all()
        details = [c for c in remaining if c.kind == "details"]
        assert len(details) == 1
        assert details[0].payload == {"from": "winner"}
        assert db.get(TmdbCache, moved_id).title_id == winner.id
    finally:
        db.rollback()
        db.close()


def test_merge_takes_the_losers_tvdb_id_year_and_release_date_without_a_unique_clash(client):
    """tvdb_id is unique per media type: the loser must let go of it before the
    winner takes it. A year the winner already has is not overwritten."""
    from datetime import date

    db = SessionLocal()
    try:
        winner, loser = _make_titles(db, tvdb_id=81189, year=2008, release_date=date(2008, 1, 20))
        winner.year = 2001  # the winner's own year must survive the merge
        db.flush()

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        db.refresh(winner)
        assert winner.tvdb_id == 81189
        assert winner.year == 2001
        assert winner.release_date == date(2008, 1, 20)
    finally:
        db.rollback()
        db.close()
