#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:50:15.696667
Revised: 2026/12/14 04:44:37.643411

A title's book <-> screen links (item 75): the films and series a book is
adapted into, or the books a film or series is based on, from Wikidata.

A first view fetches at most ``adaptations.SYNC_NEW_TITLES`` new titles;
the rest, and every stale view, are refreshed in the background, with at
most one queued refresh per title. Wikidata failing on a first view is a
503 "Adaptations are unavailable right now": the app treats that as "try later".
"""

import logging
import threading
import time

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException, status
from sqlalchemy.orm import Session

from ..catalog.title_ids import CATALOG_NAMES, catalog_key, resolve_title
from ..constants import WIKIDATA_UNAVAILABLE
from ..database import SessionLocal, get_db
from ..image_urls import title_image_url
from ..models import Title, User
from ..openlibrary.openlibrary_http import OpenLibraryUnavailable
from ..schemas.catalog import CatalogAdaptationOut
from ..users.auth import get_current_user
from ..wikidata import adaptations
from ..wikidata.wikidata_http import WikidataUnavailable
from .catalog import TITLE_ID

router = APIRouter(prefix="/catalog", tags=["catalog"])
_log = logging.getLogger(__name__)

_refreshing: dict[int, float] = {}  # title id -> when its refresh was queued (monotonic seconds)
_refreshing_lock = threading.Lock()
# Background refreshes queued or running at once. A title already in the map
# gets no second one; a full map means the title waits for a later view, so
# a crowd of views can't queue work without bound.
MAX_REFRESHES_QUEUED = 64
# A queued slot is freed by its refresh's finally. A slot whose refresh never
# ran (the response raised after queueing, or the task was dropped) expires
# after this long, so it can't hold a place for the life of the process.
REFRESH_SLOT_SECONDS = 15 * 60


def _drop_expired(now: float) -> None:
    """Frees the slots older than REFRESH_SLOT_SECONDS. Caller holds the lock."""
    for title_id, queued_at in list(_refreshing.items()):
        if now - queued_at >= REFRESH_SLOT_SECONDS:
            _log.warning("refresh of title %s never ran; its slot is freed", title_id)
            del _refreshing[title_id]


def _queue_refresh(background_tasks: BackgroundTasks, title_id: int) -> None:
    """Queues a background refresh of ``title_id`` unless one is already pending."""
    now = time.monotonic()
    with _refreshing_lock:
        _drop_expired(now)
        if title_id in _refreshing:
            return
        if len(_refreshing) >= MAX_REFRESHES_QUEUED:
            _log.info("%d refreshes already queued; title %s is refreshed on a later view", len(_refreshing), title_id)
            return
        _refreshing[title_id] = now
    background_tasks.add_task(_refresh_later, title_id)


def _refresh_later(title_id: int) -> None:
    """Background refresh of a title whose links are 30 days old, or not yet
    fetched. A failure keeps the stored rows and is logged; the next view or
    the daily task tries again."""
    try:
        with SessionLocal() as db:
            title = db.get(Title, title_id)
            if title is None or not adaptations.is_stale(title):
                return
            try:
                adaptations.refresh(db, title)
            except (WikidataUnavailable, OpenLibraryUnavailable, HTTPException) as exc:
                db.rollback()
                _log.warning("adaptations refresh of title %s failed: %r", title_id, exc)
    finally:
        with _refreshing_lock:
            _refreshing.pop(title_id, None)


def _links(db: Session, title: Title, *, user: User, background_tasks: BackgroundTasks) -> list[dict]:
    """The stored links. A title with none yet is fetched now, up to SYNC_NEW_TITLES
    new titles; what a capped fetch left is refreshed in the background."""
    if title.adaptations_checked_at is None:
        try:
            complete = adaptations.refresh(db, title, max_new=adaptations.SYNC_NEW_TITLES)
        except WikidataUnavailable as exc:
            db.rollback()
            _log.warning("adaptations of title %s unavailable on a first view: %r", title.id, exc)
            raise HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail=WIKIDATA_UNAVAILABLE) from None
        if not complete:
            _queue_refresh(background_tasks, title.id)
    elif adaptations.is_stale(title):
        _queue_refresh(background_tasks, title.id)
    return adaptations.linked_titles(db, title, user.id)


def _adaptation_answer(link: dict) -> dict:
    return {
        "id": link["title_id"],
        "type": CATALOG_NAMES[link["media_type"]],
        "title": link["title"],
        "year": link["year"],
        "poster_url": title_image_url(link["title_id"]) if link["poster_url"] else None,
        "match": link["match"],
        "in_library": link["in_library"],
    }


@router.get("/{title_id}/adaptations", response_model=list[CatalogAdaptationOut])
def catalog_adaptations(
    background_tasks: BackgroundTasks,
    title_id: int = TITLE_ID,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The films and series a book is adapted into (or on a part of it, or on the
    whole it belongs to), or the books a film or series is based on. ``match`` is
    said from the book's side."""
    title = resolve_title(db, title_id)
    catalog_key(title)  # 404 for a title the catalog has no entry for
    db.commit()
    return [_adaptation_answer(link) for link in _links(db, title, user=user, background_tasks=background_tasks)]
