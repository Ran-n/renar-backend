#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:25:35.312588
Revised: 2026/11/25 10:50:20.421973

Folding a duplicate Title into the one that holds its identity.

Happens when a transient TMDB/TVDB outage let an import create a fresh
unmatched row for a show that's already tracked under a different Title (see
catalog/titles.py's backfill_title_tmdb_id/backfill_title_tvdb_id). Without
the merge the two rows stay permanently split, and every caller resolving
the winner never sees the loser's library entries, watches, ratings,
comments, reviews or list items.
"""

import logging

from sqlalchemy.orm import Session

from ..media.image_service import gc_image
from ..models import (
    Comment,
    Episode,
    EpisodeRatingAggregate,
    LibraryEntry,
    ListItem,
    Review,
    Title,
    TmdbCache,
)

_log = logging.getLogger(__name__)

# metadata the winner takes from the loser where it has none itself
_GAP_FIELDS = (
    "poster_url",
    "backdrop_url",
    "runtime_minutes",
    "total_episodes",
    "total_seasons",
    "overview",
    "tagline",
    "imdb_id",
    "wikidata_id",
)


def merge_titles(db: Session, *, loser: Title, winner: Title) -> None:
    """Repoint every row that references `loser` onto `winner`, then delete
    `loser`.

    Where that collides with something `winner` already has (the same user's
    LibraryEntry or Review, the same list's item, a synced Episode, a cached
    TmdbCache entry), `winner`'s own copy wins, since it carries the resolved
    identity, and the loser's is dropped rather than reconciled field by
    field. Watch minutes and community ratings follow the moved entries
    through the database triggers (db_triggers.py). The caller must run this
    inside an open transaction or savepoint: it's meant for the `except
    IntegrityError` branch of a failed backfill.
    """
    if loser.id == winner.id:
        return
    _merge_library_entries(db, loser, winner)
    _merge_rows(db, Episode, (loser, winner), ("season", "episode_number"))
    _merge_rows(db, TmdbCache, (loser, winner), ("kind", "season", "language"))
    _merge_rows(db, Review, (loser, winner), ("user_id",))
    _merge_rows(db, ListItem, (loser, winner), ("list_id",))
    db.query(Comment).filter(Comment.title_id == loser.id).update({"title_id": winner.id})
    # The triggers moved every rating to the winner's aggregates, so the
    # loser's rows are down to zero.
    db.query(EpisodeRatingAggregate).filter(EpisodeRatingAggregate.title_id == loser.id).delete()
    _merge_metadata(loser, winner)
    db.flush()
    db.delete(loser)
    db.flush()
    _log.info(
        "merge_titles: merged duplicate title_id=%s (%r) into title_id=%s (%r)",
        loser.id,
        loser.title,
        winner.id,
        winner.title,
    )


def _merge_library_entries(db: Session, loser: Title, winner: Title) -> None:
    winner_users = {uid for (uid,) in db.query(LibraryEntry.user_id).filter(LibraryEntry.title_id == winner.id)}
    orphaned_images: set[int | None] = set()
    for entry in db.query(LibraryEntry).filter(LibraryEntry.title_id == loser.id):
        if entry.user_id not in winner_users:
            entry.title_id = winner.id
            continue
        _log.warning(
            "merge_titles: user_id=%s tracks both title_id=%s and title_id=%s; dropping the duplicate entry",
            entry.user_id,
            loser.id,
            winner.id,
        )
        orphaned_images |= {entry.custom_poster_image_id, entry.custom_backdrop_image_id}
        orphaned_images |= {still.still_image_id for still in entry.episode_custom_stills}
        db.delete(entry)
    db.flush()
    for image_id in orphaned_images:
        gc_image(image_id, db)


def _merge_rows(db: Session, model: type, titles: tuple[Title, Title], key: tuple[str, ...]) -> None:
    """Move `model`'s rows from the first title to the second, deleting those
    whose `key` the second already has. Deleted through the ORM, so a dropped
    review takes its likes and reports with it."""
    loser, winner = titles

    def key_of(row) -> tuple:
        return tuple(getattr(row, name) for name in key)

    taken = {key_of(row) for row in db.query(model).filter(model.title_id == winner.id)}
    for row in db.query(model).filter(model.title_id == loser.id):
        if key_of(row) in taken:
            db.delete(row)
        else:
            row.title_id = winner.id
    db.flush()


def _merge_metadata(loser: Title, winner: Title) -> None:
    # Genres via the ORM relationship, not a raw Core statement on
    # title_genres: `loser` is about to be db.delete()'d, and the ORM
    # independently manages its own secondary-table rows for that delete — a
    # Core-level DELETE here would race it and blow up with StaleDataError
    # when the ORM's cleanup finds nothing left to remove.
    winner_genre_names = {g.name for g in winner.genre_rows}
    winner.genre_rows.extend(g for g in loser.genre_rows if g.name not in winner_genre_names)
    loser.genre_rows = []
    for field in _GAP_FIELDS:
        if getattr(winner, field) is None and getattr(loser, field) is not None:
            setattr(winner, field, getattr(loser, field))
