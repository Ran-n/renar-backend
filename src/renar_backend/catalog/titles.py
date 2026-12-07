#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 00:00:00.000000
Revised: 2026/12/07 15:39:09.200238

Shared Title resolution: every place that addresses a global title by
(media_type, tmdb_id-or-title text) — library adds, imports, comments,
cross-user ratings — resolves it through here, so there is exactly one
implementation of the identity rules described on the Title model.
"""

import logging
from dataclasses import dataclass

from sqlalchemy import func as db_func
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, selectinload

from ..models import Genre, LibraryEntry, MediaType, Title, normalize_title_key
from .title_merge import merge_titles

_log = logging.getLogger(__name__)

# Reading a library entry's genres walks title_ref -> genre_rows; queries that
# return many entries attach this so it's 3 queries total instead of 1 + 2·N.
# poster_url/backdrop_url also walk custom_poster_image/custom_backdrop_image
# for premium users, so those ride along here too instead of firing 1 query
# per entry that has a custom override set.
WITH_TITLE_GENRES = (
    selectinload(LibraryEntry.title_ref).selectinload(Title.genre_rows),
    selectinload(LibraryEntry.custom_poster_image),
    selectinload(LibraryEntry.custom_backdrop_image),
)


@dataclass(frozen=True)
class TitleSpec:
    """How a caller addresses a shared Title: its media type, its identity
    (tmdb_id, else tvdb_id, else the title text) and, when it has to be
    created, the details to store on the new row."""

    media_type: MediaType
    tmdb_id: int | None = None
    title: str | None = None
    tvdb_id: int | None = None
    year: int | None = None
    poster_url: str | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    genres: list[str] | None = None


@dataclass(frozen=True)
class TitleFill:
    """Metadata offered for a Title that already exists. `title` replaces
    the stored text; the other fields only fill gaps."""

    title: str | None = None
    poster_url: str | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None


_NO_FILL = TitleFill()


def _genre_named(db: Session, name: str) -> Genre | None:
    """The genre called `name`, created if missing. Creation is race-safe
    (parallel import workers can hit the same new genre) via a savepoint."""
    genre = db.query(Genre).filter(Genre.name == name).first()
    if genre is not None:
        return genre
    try:
        with db.begin_nested():
            genre = Genre(name=name)
            db.add(genre)
    except IntegrityError:
        # another session created it between our SELECT and INSERT
        genre = db.query(Genre).filter(Genre.name == name).first()
    return genre


def resolve_genres(db: Session, names: list[str] | None) -> list[Genre]:
    """Map genre names to Genre rows, creating missing ones.

    Names are trimmed and deduplicated; creation is race-safe (parallel
    import workers can hit the same new genre) via a savepoint per insert.
    """
    cleaned = list(dict.fromkeys(n.strip()[:100] for n in (names or []) if n and n.strip()))
    genres: list[Genre] = []
    for name in cleaned:
        genre = _genre_named(db, name)
        if genre is not None:
            genres.append(genre)
        else:
            _log.error("genre %r could not be created nor found after insert race", name)
    return genres


def find_title(db: Session, spec: TitleSpec) -> Title | None:
    """Locate the shared Title row by its identity, in priority order:
    tmdb_id, then tvdb_id (TheTVDB v4 fallback for a show TMDB hasn't
    matched — see users/tvtime_import.py), then the normalized title text.
    Returns None when nobody has created that title yet.
    """
    query = db.query(Title).filter(Title.media_type == spec.media_type)
    if spec.tmdb_id is not None:
        return query.filter(Title.tmdb_id == spec.tmdb_id).first()
    if spec.tvdb_id is not None:
        return query.filter(Title.tvdb_id == spec.tvdb_id).first()
    if spec.title:
        return query.filter(Title.tmdb_id.is_(None), Title.title_key == normalize_title_key(spec.title)).first()
    return None


def escape_like(s: str) -> str:
    """Escape SQL LIKE/ILIKE wildcard characters in a user-supplied search
    string so they are matched literally rather than as patterns.

    Escapes ``\\``, ``%``, and ``_`` with a leading backslash; callers must
    pass ``escape="\\"`` to SQLAlchemy's ``like``/``ilike`` so PostgreSQL
    knows to interpret ``\\`` as the escape prefix.  Without this, a search
    for ``100%`` matches every title containing "100" followed by anything,
    and a search for ``_`` matches any single character.
    """
    return s.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")


def search_local_titles(db: Session, media_type: MediaType, query: str, *, limit: int = 10) -> list[Title]:
    """Fallback for /tmdb/search when TMDB is unreachable: substring match
    against titles Renar already knows about (tmdb_id required — these feed
    the same add/detail flow as live TMDB results, which key off it)."""
    return (
        db.query(Title)
        .filter(
            Title.media_type == media_type,
            Title.tmdb_id.isnot(None),
            Title.title.ilike(f"%{escape_like(query)}%", escape="\\"),
        )
        .order_by(Title.title)
        .limit(limit)
        .all()
    )


def popular_local_titles(db: Session, media_type: MediaType, limit: int = 20) -> list[Title]:
    """Fallback for /tmdb/trending and /tmdb/popular when TMDB is
    unreachable: titles ranked by how many users have added them, since
    there's no TMDB popularity score to fall back on locally."""
    return (
        db.query(Title)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(Title.media_type == media_type, Title.tmdb_id.isnot(None))
        .group_by(Title.id)
        .order_by(db_func.count(LibraryEntry.id).desc())
        .limit(limit)
        .all()
    )


def _fill_gaps(title_row: Title, fill: TitleFill) -> None:
    """Apply a TitleFill: the text replaces the stored one, the metadata
    only fills what the row still lacks."""
    if fill.title:
        title_row.title = fill.title
    if fill.poster_url and not title_row.poster_url:
        title_row.poster_url = fill.poster_url
    if fill.runtime_minutes and not title_row.runtime_minutes:
        title_row.runtime_minutes = fill.runtime_minutes
    if fill.total_episodes and not title_row.total_episodes:
        title_row.total_episodes = fill.total_episodes


def _settle_collision(db: Session, title_row: Title, claim: TitleSpec) -> None:
    """A concurrent worker claimed ``claim``'s identity for a different
    Title. Merge the duplicate into that Title; if nothing can be merged,
    leave ``title_row`` unmatched rather than failing the caller."""
    label, value = ("tmdb_id", claim.tmdb_id) if claim.tmdb_id is not None else ("tvdb_id", claim.tvdb_id)
    winner = find_title(db, claim)
    if winner is None or winner.id == title_row.id:
        _log.info("%s=%s already claimed by another title; leaving %r unmatched", label, value, title_row.title)
        return
    try:
        with db.begin_nested():
            merge_titles(db, loser=title_row, winner=winner)
    except IntegrityError:
        _log.warning(
            "%s=%s already claimed by title_id=%s; merge of duplicate %r also failed, leaving unmatched",
            label,
            value,
            winner.id,
            title_row.title,
        )


def backfill_title_tmdb_id(db: Session, title_row: Title, tmdb_id: int, *, fill: TitleFill = _NO_FILL) -> None:
    """Fill in tmdb_id (and any metadata the row is still missing) on a Title
    that was created without a match — e.g. a TV Time import row that
    resolved to nothing at the time, later re-imported after a transient
    TMDB failure clears up. Without this, a title-text match against that
    row's existing (tmdb_id-less) Title reconciles the entry but never
    upgrades the Title itself, so it stays degraded forever.

    `fill.title`, when given, replaces the row's stored `title` unconditionally
    (unlike the metadata fields, which only fill gaps) — an unmatched
    row's title is whatever the source gave us (a raw import name, TV
    Time's un-translated text, ...), and the newly resolved `tmdb_id` means
    that's no longer the best text available; the caller's own resolved
    title is.

    Race-safe like resolve_genres/find_or_create_title: a concurrent import
    worker claiming the same tmdb_id for a *different* Title (a genuine
    crosswalk collision, per uq_title_tmdb) is caught and skipped rather than
    raised — the caller's row still reconciles into title_row either way.
    """
    if title_row.tmdb_id is not None:
        return
    try:
        with db.begin_nested():
            title_row.tmdb_id = tmdb_id
            title_row.title_key = None
            _fill_gaps(title_row, fill)
            db.flush()
    except IntegrityError:
        _settle_collision(db, title_row, TitleSpec(title_row.media_type, tmdb_id=tmdb_id))


def backfill_title_tvdb_id(db: Session, title_row: Title, tvdb_id: int, *, fill: TitleFill = _NO_FILL) -> None:
    """TVDB counterpart to backfill_title_tmdb_id: attaches TheTVDB's own
    fallback identity to a Title that has neither tmdb_id nor tvdb_id yet —
    the case where TMDB itself has no match at all for a show TV Time gave
    a TVDB id for (see users/tvtime_import.py's TVDB fallback).

    Never touches a Title that already has *either* identity: an existing
    tmdb_id always wins (this only runs when TMDB found nothing), and an
    existing tvdb_id means some earlier run already attached one. Race-safe
    like backfill_title_tmdb_id, against the same kind of crosswalk
    collision (via uq_title_tvdb instead of uq_title_tmdb).
    """
    if title_row.tmdb_id is not None or title_row.tvdb_id is not None:
        return
    try:
        with db.begin_nested():
            title_row.tvdb_id = tvdb_id
            title_row.title_key = None
            _fill_gaps(title_row, fill)
            db.flush()
    except IntegrityError:
        _settle_collision(db, title_row, TitleSpec(title_row.media_type, tvdb_id=tvdb_id))


def find_or_create_title(db: Session, spec: TitleSpec) -> Title:
    """Find the shared Title, creating it (with its genre links) if no one
    has tracked or commented on it yet. Race-safe: a concurrent insert of
    the same identity is resolved by re-querying after the unique-index hit.
    """
    found = find_title(db, spec)
    if found:
        return found
    new_title = Title(
        media_type=spec.media_type,
        tmdb_id=spec.tmdb_id,
        tvdb_id=spec.tvdb_id,
        title_key=None if (spec.tmdb_id is not None or spec.tvdb_id is not None) else normalize_title_key(spec.title),
        title=spec.title,
        year=spec.year,
        poster_url=spec.poster_url,
        runtime_minutes=spec.runtime_minutes,
        total_episodes=spec.total_episodes,
        genre_rows=resolve_genres(db, spec.genres),
    )
    try:
        # Only the savepoint is rolled back on a collision: the caller's own
        # pending work (flushed on entry) survives, as in resolve_genres.
        with db.begin_nested():
            db.add(new_title)
    except IntegrityError:
        # another import/request created the same global Title in the meantime
        existing = find_title(db, spec)
        if existing is None:  # the savepoint is undone; nothing to return, the caller must retry
            raise
        return existing
    return new_title
