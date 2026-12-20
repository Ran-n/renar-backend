#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.022692
Revised: 2026/12/20 21:49:11.294923

The public shape of catalog answers (item 85): every result, detail and
local-fallback entry names its title by Renar id (``id``) and its kind by
``type`` (film, series or book), and every picture by a /images/ URL. The
catalog's own keys (TMDB id, Open Library work id) stay inside the backend:
they are read here and never written into an answer.
"""

import logging

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, contains_eager, selectinload

from ..catalog.title_ids import CATALOG_NAMES, supplier_column
from ..catalog.title_merge import merge_titles
from ..catalog.title_seen import upsert_seen_titles
from ..image_urls import BACKDROP_SIZE, title_image_url
from ..models import LibraryEntry, MediaType, Title, User

_log = logging.getLogger(__name__)
_OVERVIEW_MAX = 300


def poster_overrides(db: Session, user: User, kind: MediaType, *, keys: set[int]) -> dict[int, str]:
    """TMDB id -> the premium user's own poster for that title. It shows in
    that user's answers only; the shared title keeps the catalog's poster."""
    if not user.is_premium or not keys or kind == MediaType.book:
        return {}
    entries = (
        db.query(LibraryEntry)
        .join(Title, LibraryEntry.title_id == Title.id)
        .options(contains_eager(LibraryEntry.title_ref), selectinload(LibraryEntry.custom_poster_image))
        .filter(
            LibraryEntry.user_id == user.id,
            Title.media_type == kind,
            Title.tmdb_id.in_(keys),
            LibraryEntry.custom_poster_image_id.isnot(None),
        )
        .all()
    )
    return {e.title_ref.tmdb_id: e.custom_poster_url for e in entries}


def _answer(title_id: int, kind: MediaType, **fields) -> dict:
    """One catalog answer: Renar's id, its type, then the fields the caller gives."""
    return {"id": title_id, "type": CATALOG_NAMES[kind], **fields}


def search_answers(db: Session, user: User, kind: MediaType, *, raw: list[dict]) -> list[dict]:
    """Live results (TMDB or Open Library), each stored as a seen title so it
    has a Renar id. A result with no usable name gets no id and is left out."""
    ids = upsert_seen_titles(db, kind, raw)
    overrides = poster_overrides(db, user, kind, keys={r["tmdb_id"] for r in raw if "tmdb_id" in r})
    answers = []
    for result in raw:
        key = result.get(supplier_column(kind))
        title_id = ids.get(key)
        if title_id is None:
            continue
        poster = overrides.get(key) or (title_image_url(title_id) if result.get("poster_url") else None)
        answers.append(
            _answer(
                title_id,
                kind,
                title=result["title"],
                year=result.get("year"),
                poster_url=poster,
                overview=result.get("overview"),
                authors=result.get("authors", []),
                page_count=result.get("page_count"),
                vote_average=result.get("vote_average"),
                vote_count=result.get("vote_count") or 0,
            )
        )
    return answers


def local_answers(db: Session, user: User, kind: MediaType, *, titles: list[Title]) -> list[dict]:
    """The catalog's fallback when the live catalog is down: the titles Renar
    already holds, shaped like the live answers."""
    overrides = poster_overrides(db, user, kind, keys={t.tmdb_id for t in titles if t.tmdb_id is not None})
    answers = []
    for title in titles:
        poster = overrides.get(title.tmdb_id) or (title_image_url(title.id) if title.poster_url else None)
        answers.append(
            _answer(
                title.id,
                kind,
                title=title.title,
                year=title.year,
                poster_url=poster,
                overview=(title.overview or "")[:_OVERVIEW_MAX],
                authors=[],
                page_count=title.page_count,
            )
        )
    return answers


def details_answer(db: Session, title: Title, raw: dict, *, user: User) -> dict:
    """A title's detail page. The stub row is marked seen, so the answer names
    the title the catalog now holds (a merged title answers as its survivor).
    The premium user's own poster shows here as in the search and local answers."""
    kind = title.media_type
    name = raw.get("title") or title.title
    # the work the catalog resolved to (a merged Open Library work answers as its target)
    key = raw.get(supplier_column(kind)) or getattr(title, supplier_column(kind))
    ids = upsert_seen_titles(db, kind, [{**raw, supplier_column(kind): key, "title": name}])
    title_id = ids.get(key, title.id)
    if kind == MediaType.book and title_id != title.id:
        _fold_into(db, title, title_id)
    overrides = poster_overrides(db, user, kind, keys={key} if key is not None else set())
    poster = overrides.get(key) or (title_image_url(title_id) if raw.get("poster_url") else None)
    answer = _answer(
        title_id,
        kind,
        title=name,
        year=raw.get("year"),
        poster_url=poster,
        overview=raw.get("overview"),
        authors=raw.get("authors", []),
        page_count=raw.get("page_count"),
    )
    extra = {
        "backdrop_url": title_image_url(title_id, "backdrop", BACKDROP_SIZE) if raw.get("backdrop_url") else None,
        "genres": raw.get("genres", []),
        "original_title": raw.get("original_title"),
        "runtime_minutes": raw.get("runtime_minutes"),
        "total_episodes": raw.get("total_episodes"),
        "total_seasons": raw.get("total_seasons"),
        "tagline": raw.get("tagline"),
        "vote_average": raw.get("vote_average"),
        "vote_count": raw.get("vote_count") or 0,
        "show_status": raw.get("show_status"),
        "last_air_year": raw.get("last_air_year"),
        "seasons": raw.get("seasons"),
        "release_date": raw.get("release_date"),
    }
    return answer | extra


def _fold_into(db: Session, title: Title, winner_id: int) -> None:
    """A book whose Open Library work now redirects to another work: the stored
    title, with its library entries, editions and links, moves onto the title of
    the work it answers as, and the old id redirects there. Commits, as the
    answer's own upsert does."""
    winner = db.get(Title, winner_id)
    try:
        with db.begin_nested():
            merge_titles(db, loser=title, winner=winner)
    except IntegrityError as exc:  # the savepoint is undone: the stub stays as it was, unmerged
        _log.warning("book title %s not merged into title %s: %r; kept unmerged", title.id, winner_id, exc)
    db.commit()
