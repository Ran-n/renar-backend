#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.074177
Revised: 2026/12/26 03:30:40.483963

The catalog (item 85): one ``/catalog`` router for films, series and books.
Search, trending and popular name a kind (``type``); every other route names
a title by its Renar id, and the catalog's own key stays inside the backend.

Films and series come from TMDB (through its persisted cache and the local
fallback when TMDB is down: a 502/503/504 answers from Renar's own titles).
Books come from Open Library. A title no catalog knows is never listed here.
"""

import logging
from dataclasses import dataclass

from fastapi import APIRouter, Depends, HTTPException, Path, Query, status
from sqlalchemy.orm import Session

from ..catalog.book_titles import named_as_stored
from ..catalog.title_ids import CATALOG_TYPES, catalog_key, resolve_title
from ..catalog.title_search import popular_local_titles, search_local_titles
from ..database import get_db
from ..models import MediaType, User
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound
from ..schemas import PG_INT32_MAX
from ..schemas.catalog import CatalogDetailsOut, CatalogResultOut, CatalogType
from ..tmdb.tmdb_http import TMDB_KIND, tmdb_get
from ..tmdb.tmdb_store import TMDB_LOCALE, TmdbFetch, cached_tmdb
from ..users.auth import get_current_user
from ._catalog_answers import details_answer, local_answers, search_answers
from ._catalog_map import malformed_is_unavailable, map_details, map_results

router = APIRouter(prefix="/catalog", tags=["catalog"])
_log = logging.getLogger(__name__)

LANGUAGE = Query(default="en", pattern="^(en|gl|pt|es|eo)$")
_QUERY = Query(min_length=1, max_length=200, pattern=r"^\s*\S[\s\S]*$")
_KIND = Query(alias="type")
TITLE_ID = Path(ge=1, le=PG_INT32_MAX)

# tmdb_get raises these when TMDB itself is unreachable, misconfigured or
# erroring (not for a 404, which means TMDB answered and has no such title).
# Only these fall back to Renar's own titles.
_TMDB_DOWN_STATUSES = {
    status.HTTP_502_BAD_GATEWAY,
    status.HTTP_503_SERVICE_UNAVAILABLE,
    status.HTTP_504_GATEWAY_TIMEOUT,
}
_SEARCH_LIMIT = 10
_LIST_LIMIT = 20


def _locale_params(language: str) -> dict | None:
    locale = TMDB_LOCALE.get(language)
    return {"language": locale} if locale else None


def _check_tmdb_down(exc: HTTPException) -> None:
    """Re-raise unless TMDB itself is unreachable or erroring."""
    if exc.status_code not in _TMDB_DOWN_STATUSES:
        raise exc


@dataclass(frozen=True)
class _TmdbList:
    """Which TMDB list a route reads: its kind, its path and its query."""

    kind: MediaType
    path: str
    params: dict | None


def _tmdb_answers(db: Session, user: User, what: _TmdbList) -> list[dict]:
    """A TMDB list (search, trending, popular) as catalog answers, or the local
    titles of the same kind when TMDB is down."""
    try:
        data = tmdb_get(what.path, what.params)
    except HTTPException as exc:
        _check_tmdb_down(exc)
        _log.warning("TMDB list unreachable (%s), falling back to the local titles of kind %s", exc.detail, what.kind)
        return local_answers(db, user, what.kind, titles=popular_local_titles(db, what.kind, limit=_LIST_LIMIT))
    with malformed_is_unavailable(what.path):
        raw = map_results(data.get("results", []), _LIST_LIMIT)
    return search_answers(db, user, what.kind, raw=raw)


@router.get("/search", response_model=list[CatalogResultOut])
def search_catalog(
    q: str = _QUERY,
    kind: CatalogType = _KIND,
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Titles matching ``q`` of one kind. Films and series come from the screen
    catalog (the local titles when it is down); books from the book catalog."""
    media_type = CATALOG_TYPES[kind]
    if kind == CatalogType.book:
        return search_answers(db, user, media_type, raw=openlibrary_api.search(q.strip(), language))
    try:
        data = tmdb_get(
            f"/search/{TMDB_KIND[media_type.value]}",
            {"query": q, "include_adult": "false", **(_locale_params(language) or {})},
        )
    except HTTPException as exc:
        _check_tmdb_down(exc)
        _log.warning("TMDB search unreachable (%s), falling back to local titles for %r", exc.detail, q)
        titles = search_local_titles(db, media_type, q, limit=_SEARCH_LIMIT)
        return local_answers(db, user, media_type, titles=titles)
    with malformed_is_unavailable("search"):
        raw = map_results(data.get("results", [])[:_SEARCH_LIMIT])
    return search_answers(db, user, media_type, raw=raw)


@router.get("/trending", response_model=list[CatalogResultOut])
def trending_catalog(
    kind: CatalogType = _KIND,
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """This week's trending titles of one kind; for books, the book catalog's daily list."""
    media_type = CATALOG_TYPES[kind]
    if kind == CatalogType.book:
        return search_answers(db, user, media_type, raw=openlibrary_api.trending("daily"))
    return _tmdb_answers(
        db, user, _TmdbList(media_type, f"/trending/{TMDB_KIND[media_type.value]}/week", _locale_params(language))
    )


@router.get("/popular", response_model=list[CatalogResultOut])
def popular_catalog(
    kind: CatalogType = _KIND,
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The most popular titles of one kind. The book catalog has no popular list:
    for books, a year of trending is the nearest steady one."""
    media_type = CATALOG_TYPES[kind]
    if kind == CatalogType.book:
        return search_answers(db, user, media_type, raw=openlibrary_api.trending("yearly"))
    return _tmdb_answers(
        db, user, _TmdbList(media_type, f"/{TMDB_KIND[media_type.value]}/popular", _locale_params(language))
    )


@router.get("/{title_id}", response_model=CatalogDetailsOut)
def catalog_details(
    title_id: int = TITLE_ID,
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """A title's full detail page, for any kind."""
    title = resolve_title(db, title_id)
    key = catalog_key(title)
    if title.media_type == MediaType.book:
        try:
            raw = openlibrary_api.work(key, language)
        except OpenLibraryNotFound:
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None
        return details_answer(db, title, named_as_stored(db, title, raw), user=user)
    path = f"/{TMDB_KIND[title.media_type.value]}/{key}"
    data = cached_tmdb(db, title.media_type, key, fetch=TmdbFetch("details", path, language=language))
    with malformed_is_unavailable("details"):
        # checked against the answer's own model here: a field of the wrong type is the 502, not a 500 on the way out
        return CatalogDetailsOut.model_validate(
            details_answer(db, title, map_details(title.media_type.value, key, data), user=user)
        )
