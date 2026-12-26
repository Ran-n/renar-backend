#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 00:00:00.000000
Revised: 2026/12/26 03:30:40.344475

Shared Title resolution: every place that addresses a global title by
(media_type, tmdb_id, else tvdb_id, else a book's openlibrary_work_id, else
the title text) — library adds, imports, comments,
cross-user ratings — resolves it through here, so there is exactly one
implementation of the identity rules described on the Title model.
"""

import logging
from dataclasses import dataclass, replace

from sqlalchemy import select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, selectinload

from ..models import Genre, LibraryEntry, MediaType, Title, TitleAuthor, normalize_title_key
from .authors import AuthorSpec, set_title_authors
from .title_merge import merge_titles

_log = logging.getLogger(__name__)

# The longest title_key the column holds; read from the column, so the two cannot drift.
TITLE_KEY_MAX = Title.__table__.c.title_key.type.length


def title_key_of(title: str) -> str:
    """A title's key as the column holds it: its normalised text, cut to the column.
    Casefolding can lengthen text ("ß" becomes "ss"), so a long title's key can be longer
    than the column. Every stored key and every lookup by key goes through here."""
    return normalize_title_key(title)[:TITLE_KEY_MAX]


# Reading a library entry's genres walks title_ref -> genre_rows; queries that
# return many entries attach this so it's 3 queries total instead of 1 + 2·N.
# poster_url/backdrop_url also walk custom_poster_image/custom_backdrop_image
# for premium users, so those ride along here too instead of firing 1 query
# per entry that has a custom override set.
WITH_TITLE_GENRES = (
    selectinload(LibraryEntry.title_ref).selectinload(Title.genre_rows),
    selectinload(LibraryEntry.title_ref).selectinload(Title.author_links).selectinload(TitleAuthor.author),
    selectinload(LibraryEntry.custom_poster_image),
    selectinload(LibraryEntry.custom_backdrop_image),
    selectinload(LibraryEntry.edition),
)


@dataclass(frozen=True)
class TitleSpec:
    """How a caller addresses a shared Title: its media type, its identity
    (tmdb_id, else tvdb_id, else a book's openlibrary_work_id, else the title
    text) and, when it has to be created, the details to store on the new row."""

    media_type: MediaType
    tmdb_id: int | None = None
    title: str | None = None
    tvdb_id: int | None = None
    year: int | None = None
    poster_url: str | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    genres: list[str] | None = None
    openlibrary_work_id: str | None = None
    page_count: int | None = None
    authors: tuple[AuthorSpec, ...] = ()

    @property
    def has_external_id(self) -> bool:
        return self.tmdb_id is not None or self.tvdb_id is not None or self.openlibrary_work_id is not None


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
        _log.info("genre %r was created by another session; using it", name)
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
    matched — see users/tvtime_import.py), then a book's Open Library work
    id, then the normalized title text.
    Returns None when nobody has created that title yet.
    """
    query = db.query(Title).filter(Title.media_type == spec.media_type)
    if spec.tmdb_id is not None:
        return query.filter(Title.tmdb_id == spec.tmdb_id).first()
    if spec.tvdb_id is not None:
        return query.filter(Title.tvdb_id == spec.tvdb_id).first()
    if spec.openlibrary_work_id is not None:
        return query.filter(Title.openlibrary_work_id == spec.openlibrary_work_id).first()
    if spec.title:
        return query.filter(Title.tmdb_id.is_(None), Title.title_key == title_key_of(spec.title)).first()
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


def fill_from_spec(db: Session, title_row: Title, spec: TitleSpec) -> None:
    """A stub (item 84) or a title first named by a comment has only what its
    first answer gave: an add onto it takes the caller's runtime, episode
    count, poster, year and genres wherever the row still lacks them."""
    _fill_gaps(
        title_row,
        TitleFill(poster_url=spec.poster_url, runtime_minutes=spec.runtime_minutes, total_episodes=spec.total_episodes),
    )
    if title_row.year is None:
        title_row.year = spec.year
    if not title_row.genre_rows and spec.genres:
        title_row.genre_rows = resolve_genres(db, spec.genres)


def claim_number(db: Session, title_row: Title, spec: TitleSpec) -> bool:
    """Give a Title ``spec``'s number (its TMDB id, else its TVDB id) with its text and whatever
    metadata the row still lacks. False, and the row stays as it was, when another Title holds that
    number already or takes it at the same moment (uq_title_tmdb/uq_title_tvdb)."""
    try:
        with db.begin_nested():
            if spec.tmdb_id is not None:
                title_row.tmdb_id = spec.tmdb_id
            else:
                title_row.tvdb_id = spec.tvdb_id
            title_row.title_key = None
            _fill_gaps(title_row, TitleFill(spec.title, spec.poster_url, spec.runtime_minutes, spec.total_episodes))
            db.flush()
    except IntegrityError:
        return False
    return True


def _settle_collision(db: Session, title_row: Title, tmdb_id: int) -> None:
    """Another Title holds ``tmdb_id``. Merge the duplicate into that Title; if nothing can be
    merged, leave ``title_row`` unmatched rather than failing the caller."""
    winner = find_title(db, TitleSpec(title_row.media_type, tmdb_id=tmdb_id))
    if winner is None or winner.id == title_row.id:
        _log.info("tmdb_id=%s already claimed by another title; leaving %r unmatched", tmdb_id, title_row.title)
        return
    try:
        with db.begin_nested():
            merge_titles(db, loser=title_row, winner=winner)
    except IntegrityError:
        _log.warning(
            "tmdb_id=%s already claimed by title_id=%s; merge of duplicate %r also failed, leaving unmatched",
            tmdb_id,
            winner.id,
            title_row.title,
        )


def backfill_title_tmdb_id(db: Session, title_row: Title, tmdb_id: int, *, fill: TitleFill = _NO_FILL) -> None:
    """Fill in tmdb_id (and any metadata the row is still missing) on a Title
    that was created without a match, for everybody who uses it: what the
    server's own daily match does (social/notifier.py). An import never comes
    here, since it may not merge titles for others (catalog/title_claims.py).

    `fill.title`, when given, replaces the row's stored `title` unconditionally
    (unlike the metadata fields, which only fill gaps) — an unmatched
    row's title is whatever the source gave us (a raw import name, TV
    Time's un-translated text, ...), and the newly resolved `tmdb_id` means
    that's no longer the best text available; the caller's own resolved
    title is.

    When a *different* Title holds the tmdb_id already, the row is merged into it.
    """
    if title_row.tmdb_id is not None:
        return
    spec = TitleSpec(
        title_row.media_type,
        tmdb_id=tmdb_id,
        title=fill.title,
        poster_url=fill.poster_url,
        runtime_minutes=fill.runtime_minutes,
        total_episodes=fill.total_episodes,
    )
    if not claim_number(db, title_row, spec):
        _settle_collision(db, title_row, tmdb_id)


def lock_for_reference(db: Session, title: Title | None) -> Title | None:
    """``title`` locked (FOR NO KEY UPDATE, so its adders take turns) until the
    request's transaction ends, or None when it is None or the title cleanup (catalog/title_gc.py) deleted it
    first. The cleanup locks a title before it checks for references, so its
    lock waits for this one, and then the reference the request writes is seen
    and the title is kept. A title the cleanup locked first is gone here, and
    the caller treats it as new."""
    if title is None:
        return None
    still_there = db.scalar(select(Title.id).where(Title.id == title.id).with_for_update(key_share=True))
    return title if still_there is not None else None


def _locked_match(db: Session, spec: TitleSpec) -> Title | None:
    """The Title ``spec`` addresses, locked (lock_for_reference). One found by its name is that
    title only while it keeps the name: an import may have numbered it, as another series, while
    this waited for its lock, and then nobody has the name any more."""
    found = lock_for_reference(db, find_title(db, spec))
    if found is None or spec.has_external_id:
        return found
    still_named = select(Title.id).where(Title.id == found.id, Title.title_key == title_key_of(spec.title))
    return found if db.scalar(still_named) is not None else None


def find_or_create_title(db: Session, spec: TitleSpec) -> Title:
    """Find the shared Title, creating it (with its genre links) if no one
    has tracked or commented on it yet. Race-safe: a concurrent insert of
    the same identity is resolved by re-querying after the unique-index hit.
    The title found is locked for the caller's transaction (lock_for_reference).
    """
    found = _locked_match(db, spec)
    if found:
        if spec.media_type != MediaType.book:  # a book is filled from Open Library only (book_titles.py)
            fill_from_spec(db, found, spec)
        return found
    try:
        return _insert_title(db, spec)
    except IntegrityError:
        # another import/request created the same global Title in the meantime
        existing = _locked_match(db, spec)
        if existing is None and spec.tmdb_id is not None:
            existing = _adopt_tvdb_only_title(db, spec)
        if existing is not None:
            _log.info("title %r was created by another request meanwhile; using it", spec.title)
            return existing
        if spec.tmdb_id is not None and _is_tvdb_number_taken(db, spec):
            _log.warning("tvdb_id=%s is another title's; storing %r without it", spec.tvdb_id, spec.title)
            return find_or_create_title(db, replace(spec, tvdb_id=None))
        # gone again by the time it was found (the title cleanup), as the found branch treats it: insert once more
        _log.warning("title %r collided on insert and was gone when found again; inserting it once more", spec.title)
        return _insert_title(db, spec)


def _is_tvdb_number_taken(db: Session, spec: TitleSpec) -> bool:
    """Whether a Title holds ``spec``'s tvdb_id."""
    return spec.tvdb_id is not None and find_title(db, TitleSpec(spec.media_type, tvdb_id=spec.tvdb_id)) is not None


def _adopt_tvdb_only_title(db: Session, spec: TitleSpec) -> Title | None:
    """The Title that holds ``spec``'s tvdb_id with no tmdb_id yet (an earlier TVDB-fallback
    import made it), given ``spec``'s tmdb_id, so a TMDB-matched row lands on it instead of
    failing on uq_title_tvdb. A Title that already has a different tmdb_id is no match, and one
    whose tmdb_id another Title took meanwhile stays apart: that other one is the match."""
    if spec.tvdb_id is None:
        return None
    held = lock_for_reference(
        db,
        db.query(Title)
        .filter(Title.media_type == spec.media_type, Title.tvdb_id == spec.tvdb_id, Title.tmdb_id.is_(None))
        .first(),
    )
    if held is None:
        return None
    claim_number(db, held, spec)
    return lock_for_reference(db, find_title(db, spec))


def _insert_title(db: Session, spec: TitleSpec) -> Title:
    """The new shared Title for ``spec``, with its genres and authors. A collision undoes only
    the savepoint, so the caller's own pending work (flushed on entry) survives, as in resolve_genres."""
    new_title = Title(
        media_type=spec.media_type,
        tmdb_id=spec.tmdb_id,
        tvdb_id=spec.tvdb_id,
        openlibrary_work_id=spec.openlibrary_work_id,
        title_key=None if spec.has_external_id else title_key_of(spec.title),
        title=spec.title,
        year=spec.year,
        poster_url=spec.poster_url,
        runtime_minutes=spec.runtime_minutes,
        total_episodes=spec.total_episodes,
        page_count=spec.page_count,
        genre_rows=resolve_genres(db, spec.genres),
    )
    with db.begin_nested():
        db.add(new_title)
        set_title_authors(db, new_title, list(spec.authors))
    return new_title
