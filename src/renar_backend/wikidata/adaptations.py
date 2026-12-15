#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.723010
Revised: 2026/12/14 18:48:50.388576

Book <-> screen links from Wikidata (item 75): fetched once, stored in
``title_adaptations``, read from there, and refreshed when 30 days old.

A title's ``adaptations_checked_at`` says when its side was last asked; an
empty answer is stored as checked too, so it isn't asked again for 30 days.
The titles at the other end are created as needed: a film or series from
TMDB (an id TMDB no longer knows is dropped, logged at INFO), a book from
Open Library. A first view creates at most SYNC_NEW_TITLES of them; a capped
answer is not stamped, so the rest is left for the background refresh.
"""

import logging
from collections.abc import Callable
from datetime import datetime, timedelta
from typing import NamedTuple

from fastapi import HTTPException, status
from sqlalchemy import exists, select
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import InstrumentedAttribute, Session

from ..catalog.titles import TitleSpec, find_title
from ..models import AdaptationMatch, LibraryEntry, MediaType, Title, TitleAdaptation, utcnow
from ..openlibrary.openlibrary_http import OpenLibraryUnavailable
from .adaptation_queries import ITEM_ID, ROW_LIMIT, book_rows, books_of_screen_query, screen_rows, screens_of_book_query
from .link_titles import book_title, screen_title, tmdb_details
from .wikidata_http import WikidataUnavailable, sparql

_log = logging.getLogger(__name__)

REFRESH_AFTER = timedelta(days=30)
# A title whose refresh failed is asked again this long after the failure: its
# stamp is moved to match, so it stops heading the due queue every run.
RETRY_AFTER = timedelta(days=1)
# The titles one request may create from Wikidata's rows. A new Open Library
# work costs two calls and a new TMDB title one or two, so a first view of a
# title with 200 links would hold the request for minutes; the rest are made by
# the background refresh, which has no cap.
SYNC_NEW_TITLES = 5


def is_stale(title: Title) -> bool:
    """Whether the title's links were never fetched or are 30 days old."""
    checked = title.adaptations_checked_at
    return checked is None or checked < utcnow() - REFRESH_AFTER


def _sides(title: Title) -> tuple[InstrumentedAttribute, InstrumentedAttribute]:
    """(the title's own column, the other end's column) of the link table."""
    if title.media_type == MediaType.book:
        return TitleAdaptation.source_title_id, TitleAdaptation.adaptation_title_id
    return TitleAdaptation.adaptation_title_id, TitleAdaptation.source_title_id


class _Links(NamedTuple):
    """An answer's links: (book id, screen id, match), and whether links missing
    from it are gone. False when Wikidata cut the answer short: the rows past the
    cut are unknown, not removed, so the stored ones are kept."""

    pairs: list[tuple[int, int, str]]
    prune: bool


def _upsert(db: Session, pairs: list[tuple[int, int, str]], now: datetime) -> dict[tuple[int, int], str]:
    """Insert or update ``pairs`` in one statement, one row per (book, screen)
    (the last match wins). Returns the stored pairs by key."""
    by_key = {
        (source_id, adaptation_id): match for source_id, adaptation_id, match in pairs if source_id != adaptation_id
    }
    if not by_key:
        return by_key
    rows = [
        {"source_title_id": s, "adaptation_title_id": a, "match": AdaptationMatch(m), "fetched_at": now}
        for (s, a), m in by_key.items()
    ]
    statement = pg_insert(TitleAdaptation).values(rows)
    db.execute(
        statement.on_conflict_do_update(
            index_elements=["source_title_id", "adaptation_title_id"],
            set_={"match": statement.excluded.match, "fetched_at": statement.excluded.fetched_at},
        )
    )
    return by_key


def _lock_live(db: Session, pairs: list[tuple[int, int, str]], owner_id: int) -> set[int]:
    """The ids among ``owner_id`` and the pairs' titles that still exist, each
    locked for this transaction (catalog/titles.py lock_for_reference) in id order,
    as the title cleanup locks them. 404 when the owner itself was deleted."""
    ids = {owner_id} | {tid for source_id, adaptation_id, _ in pairs for tid in (source_id, adaptation_id)}
    live = set(db.scalars(select(Title.id).where(Title.id.in_(ids)).order_by(Title.id).with_for_update(key_share=True)))
    if owner_id not in live:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return live


def _store(db: Session, links: _Links, title: Title, *, stamp: bool) -> bool:
    """Make ``links`` the title's links on its side of the table, and mark the
    title checked when ``stamp`` is set. Links the answer no longer names are
    removed only when ``links.prune`` is set. A link to a title deleted since
    it was found is left out (the title cleanup got there first) and the title
    is not stamped. Returns False when that happened."""
    now = utcnow()
    side, other = _sides(title)
    live = _lock_live(db, links.pairs, title.id)
    pairs = [(s, a, m) for s, a, m in links.pairs if s in live and a in live]
    complete = len(pairs) == len(links.pairs)
    kept = [
        adaptation_id if side is TitleAdaptation.source_title_id else source_id
        for source_id, adaptation_id in _upsert(db, pairs, now)
    ]
    if links.prune:
        db.query(TitleAdaptation).filter(side == title.id, other.notin_(kept)).delete(synchronize_session=False)
    if stamp and complete:
        title.adaptations_checked_at = now
    db.commit()
    return complete


def _resolve_links(rows, *, known: Callable, make: Callable, max_new: int | None) -> tuple[list[tuple[int, str]], bool]:
    """(title id, match) for each row, creating at most ``max_new`` titles that
    aren't stored yet (``make``), and whether every row was resolved. ``known``
    finds a row's stored title without a catalog call, so only new ones count."""
    found: list[tuple[int, str]] = []
    unknown = []
    for key, match in rows:
        title = known(key)
        if title is None:
            unknown.append((key, match))
        else:
            found.append((title.id, match))
    asked = unknown if max_new is None else unknown[:max_new]
    for key, match in asked:
        title = make(key)
        if title is not None:
            found.append((title.id, match))
    return found, len(asked) == len(unknown)


def _ask(query: str, title: Title) -> tuple[list[dict], bool]:
    """Wikidata's rows for ``query``, and whether the answer hit the row limit:
    the rows past it are never read, so the caller must not treat them as gone."""
    rows = sparql(query)
    cut = len(rows) >= ROW_LIMIT
    if cut:
        _log.warning(
            "Wikidata's answer for title %s reached its %d-row limit; later rows are not read", title.id, ROW_LIMIT
        )
    return rows, cut


def refresh_book(db: Session, book: Title, *, max_new: int | None = None) -> bool:
    """Ask Wikidata which films and series are based on ``book`` and store the
    answer. False when ``max_new`` left some of them for a later refresh, or a
    title they name was deleted meanwhile."""
    raw, cut = _ask(screens_of_book_query(book.openlibrary_work_id), book)
    found, complete = _resolve_links(
        [((media_type, tmdb_id), match) for media_type, tmdb_id, match in screen_rows(raw)],
        known=lambda key: find_title(db, TitleSpec(MediaType(key[0]), tmdb_id=key[1])),
        make=lambda key: screen_title(db, MediaType(key[0]), key[1]),
        max_new=max_new,
    )
    links = _Links([(book.id, screen_id, match) for screen_id, match in found], prune=not cut)
    return _store(db, links, book, stamp=complete) and complete


def _wikidata_item(screen: Title) -> str | None:
    """The screen title's Wikidata item: the stored one, else TMDB's external ids (then stored)."""
    if screen.wikidata_id and ITEM_ID.fullmatch(screen.wikidata_id):
        return screen.wikidata_id
    if screen.tmdb_id is None:  # a title typed by hand: nothing to look it up by
        return None
    ids = tmdb_details(screen.media_type, screen.tmdb_id, "/external_ids") or {}
    item = ids.get("wikidata_id")
    if not isinstance(item, str) or not ITEM_ID.fullmatch(item):
        return None
    screen.wikidata_id = item
    return item


def refresh_screen(db: Session, screen: Title, *, max_new: int | None = None) -> bool:
    """Ask Wikidata which books ``screen`` (a film or series) is based on and store the
    answer. False when ``max_new`` left some of them for a later refresh."""
    item = _wikidata_item(screen)
    raw, cut = _ask(books_of_screen_query(item), screen) if item else ([], False)
    found, complete = _resolve_links(
        book_rows(raw),
        known=lambda work_id: find_title(db, TitleSpec(MediaType.book, openlibrary_work_id=work_id)),
        make=lambda work_id: book_title(db, work_id),
        max_new=max_new,
    )
    links = _Links([(book_id, screen.id, match) for book_id, match in found], prune=not cut)
    return _store(db, links, screen, stamp=complete) and complete


def refresh(db: Session, title: Title, *, max_new: int | None = None) -> bool:
    """Refresh a book's or a screen title's links, whichever ``title`` is. False
    when ``max_new`` left some for a later refresh."""
    if title.media_type == MediaType.book:
        return refresh_book(db, title, max_new=max_new)
    return refresh_screen(db, title, max_new=max_new)


def linked_titles(db: Session, title: Title, user_id: int) -> list[dict]:
    """The titles at the other end of ``title``'s stored links, as candidates
    with their ``match`` and whether ``user_id`` has them in the library."""
    side, other = _sides(title)
    in_library = exists().where(LibraryEntry.user_id == user_id, LibraryEntry.title_id == Title.id)
    rows = db.execute(
        select(Title, TitleAdaptation.match, in_library)
        .join(TitleAdaptation, other == Title.id)
        .where(side == title.id)
        .order_by(Title.year.asc().nullslast(), Title.title)
    ).all()
    return [
        {
            "media_type": linked.media_type,
            "title_id": linked.id,
            "tmdb_id": linked.tmdb_id,
            "openlibrary_work_id": linked.openlibrary_work_id,
            "title": linked.title,
            "year": linked.year,
            "poster_url": linked.poster_url,
            "match": match,
            "in_library": owned,
        }
        for linked, match, owned in rows
    ]


REFRESH_BATCH = 200


def _defer_retry(db: Session, title_id: int) -> None:
    """Moves a failed title's stamp so it is due again after RETRY_AFTER, behind
    every title that is due now (the due queue is oldest first)."""
    title = db.get(Title, title_id)
    if title is not None:
        title.adaptations_checked_at = utcnow() - REFRESH_AFTER + RETRY_AFTER
        db.commit()


class AdaptationRefreshFailed(Exception):
    """Some titles failed to refresh for a reason other than an outage. The
    others were refreshed and the failed ones are due again after RETRY_AFTER;
    raised after the run so the task run is recorded as failed."""


def _rollback_and_defer(db: Session, title_id: int) -> None:
    """After a failed refresh: undo its half-done writes, then move the title's stamp (_defer_retry)."""
    db.rollback()
    _defer_retry(db, title_id)


def refresh_oldest(db: Session, limit: int = REFRESH_BATCH) -> int:
    """The daily task (``adaptations_refresh``): refresh the titles whose
    links are 30 days old, oldest first, at most ``limit``. Titles never
    looked at are left alone (their first view fetches them). A title that
    fails (a TMDB error) is logged and due again after RETRY_AFTER, one deleted
    since the query is skipped. Wikidata or Open Library being down ends the
    run, which the task loop logs, but the title it failed on is due again only
    after RETRY_AFTER too, so one work that keeps failing can't hold the head of
    the queue. Any other error on a title is logged with its traceback and that
    title is due again after RETRY_AFTER like the others; the rest of the run
    goes on, and the run then raises AdaptationRefreshFailed so it is recorded
    as failed. Returns the titles refreshed."""
    due = (
        db.query(Title.id)
        .filter(Title.adaptations_checked_at < utcnow() - REFRESH_AFTER)
        .order_by(Title.adaptations_checked_at)
        .limit(limit)
        .all()
    )
    done = failed = 0
    for (title_id,) in due:
        title = db.get(Title, title_id)
        if title is None:  # deleted by the title cleanup meanwhile
            continue
        try:
            refresh(db, title)
            done += 1
        except HTTPException as exc:
            _log.warning("adaptations refresh of title %s skipped, retried in %s: %r", title_id, RETRY_AFTER, exc)
            _rollback_and_defer(db, title_id)
        except (WikidataUnavailable, OpenLibraryUnavailable):
            _log.warning("adaptations refresh stopped at title %s, which is retried in %s", title_id, RETRY_AFTER)
            _rollback_and_defer(db, title_id)
            raise
        except Exception:
            _log.exception("adaptations refresh of title %s failed, retried in %s", title_id, RETRY_AFTER)
            _rollback_and_defer(db, title_id)
            failed += 1
    if failed:
        raise AdaptationRefreshFailed(f"{failed} title(s) failed to refresh; the rest were refreshed")
    return done
