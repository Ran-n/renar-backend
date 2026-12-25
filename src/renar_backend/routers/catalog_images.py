#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.107520
Revised: 2026/12/25 19:50:20.653475

The ``/images/`` routes (item 85): a title's poster, backdrop and episode
still, a person's photo, an edition's cover and an alternate artwork picked
from the catalog. Public, like the image proxy before them: an image widget
can't send an Authorization header, so the guards are the size list, a per-IP
budget for pictures not stored yet, remembered misses and a limiter of their
own. A picture is fetched once and then served from the image store, unless
its caller has had many stored in the last hour or the store has no room left
(media/store_room.py): then it is only passed on.
"""

import logging
from pathlib import Path

import anyio
from fastapi import APIRouter, HTTPException, Query, Request, status
from fastapi import Path as PathParam
from fastapi.responses import FileResponse, Response

from .. import site_settings
from ..database import RequestSessionLocal
from ..image_urls import BACKDROP_SIZE, PERSON_SIZE, POSTER_SIZE, STILL_SIZE
from ..media.fetch_budget import FetchBudget, MissCache
from ..media.image_cache import store_external_image, stored_external_image
from ..media.store_room import StoreRoom
from ..schemas import PG_INT32_MAX, SEASON_MIN
from ..users.security import client_ip
from ._picture_sources import (
    EpisodeRef,
    Picture,
    PictureMissing,
    PictureUnavailable,
    artwork_picture,
    cover_picture,
    edition_picture,
    person_picture,
    still_picture,
    title_picture,
)

router = APIRouter(prefix="/images", tags=["images"])
_log = logging.getLogger(__name__)

# Keyed by the picture itself (an artwork id names a catalog file): never changes.
_IMMUTABLE = {"Cache-Control": "public, max-age=31536000, immutable"}
# Keyed by a Renar id (a title, person, edition or cover): a TMDB refresh or a
# title merge can change what the id shows, so it is only cached for an hour.
_BY_ID = {"Cache-Control": "public, max-age=3600"}
_CTYPES = {".png": "image/png", ".webp": "image/webp"}
# Pictures not stored yet that one IP may fetch in an hour: a first look
# through a big library stays well under it, a crawler doesn't. A missing
# picture is asked once an hour.
IMAGE_FETCHES_PER_HOUR = 2000
_fetches = FetchBudget(IMAGE_FETCHES_PER_HOUR, window=3600)
# Bytes one IP may have stored in an hour: 2000 posters take about 120 MB.
STORED_BYTES_PER_HOUR = 150_000_000
_stored = FetchBudget(STORED_BYTES_PER_HOUR, window=3600)
_room = StoreRoom()
_missing = MissCache(ttl=3600, size=4096)
# Image work runs on its own thread budget, so a picture storm can only delay
# other pictures, never the rest of the API.
_limiter = anyio.CapacityLimiter(40)
_SIZE = Query(default=POSTER_SIZE)


def _cached(picture: Picture) -> Path | None:
    with RequestSessionLocal() as db:
        return stored_external_image(db, picture.store, picture.key)


def _within_byte_budget(ip: str, size: int) -> bool:
    return ip in site_settings.snapshot().exempt_ips or _stored.take(ip, cost=size)


def _fetch_and_store(picture: Picture, ip: str) -> bytes:
    """Blocking: fetch from the catalog and keep the bytes in the image store,
    if ``ip`` and the store still have room for them."""
    try:
        data = picture.fetch()
    except PictureMissing:
        _log.info("picture %s is not in the catalog; remembered as missing for an hour", picture.key)
        _missing.add(picture.key)
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None
    except PictureUnavailable:  # a server error is not a missing picture: not remembered
        _log.warning("picture %s: the catalog failed to answer; asked again next time", picture.key)
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None
    if _within_byte_budget(ip, len(data)):
        with RequestSessionLocal() as db:
            if _room.take(db, len(data)):
                store_external_image(db, picture.store, picture.key, data=data)
    return data


def _spend_a_fetch(request: Request) -> None:
    ip = client_ip(request)
    if ip in site_settings.snapshot().exempt_ips or _fetches.take(ip):
        return
    _log.warning("image fetch budget used up for %s", ip)
    raise HTTPException(
        status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail="Too many new images", headers={"Retry-After": "600"}
    )


async def _serve(request: Request, resolve, *, headers: dict[str, str]) -> Response:
    """One picture: from the store, or fetched once (within the IP budget).
    ``resolve`` runs first and may itself spend budget (a still's season payload)."""
    picture = await anyio.to_thread.run_sync(resolve, limiter=_limiter)
    ctype = _CTYPES.get(Path(picture.key).suffix, "image/jpeg")
    cached = await anyio.to_thread.run_sync(_cached, picture, limiter=_limiter)
    if cached is not None:
        return FileResponse(cached, media_type=ctype, headers=headers)
    if picture.key in _missing:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    _spend_a_fetch(request)
    content = await anyio.to_thread.run_sync(_fetch_and_store, picture, client_ip(request), limiter=_limiter)
    return Response(content, media_type=ctype, headers=headers)


@router.get("/titles/{title_id}/poster")
async def title_poster(request: Request, title_id: int = PathParam(ge=1, le=PG_INT32_MAX), size: str = _SIZE):
    """A title's poster (its catalog poster, or the cover of a book)."""
    return await _serve(request, lambda: title_picture(title_id, "poster", size), headers=_BY_ID)


@router.get("/titles/{title_id}/backdrop")
async def title_backdrop(
    request: Request, title_id: int = PathParam(ge=1, le=PG_INT32_MAX), size: str = Query(default=BACKDROP_SIZE)
):
    """A film's or series' backdrop."""
    return await _serve(request, lambda: title_picture(title_id, "backdrop", size), headers=_BY_ID)


@router.get("/titles/{title_id}/seasons/{season}/episodes/{episode}/still")
async def episode_still(
    request: Request,
    title_id: int = PathParam(ge=1, le=PG_INT32_MAX),
    season: int = PathParam(ge=SEASON_MIN, le=PG_INT32_MAX),
    episode: int = PathParam(ge=1, le=PG_INT32_MAX),
    size: str = Query(default=STILL_SIZE),
):
    """One episode's still of a series."""
    ref = EpisodeRef(title_id, season, episode)
    return await _serve(
        request,
        lambda: still_picture(ref, size=size, on_fetch=lambda: _spend_a_fetch(request)),
        headers=_BY_ID,
    )


@router.get("/people/{person_id}")
async def person_photo(
    request: Request, person_id: int = PathParam(ge=1, le=PG_INT32_MAX), size: str = Query(default=PERSON_SIZE)
):
    """A cast or crew member's photo."""
    return await _serve(request, lambda: person_picture(person_id, size), headers=_BY_ID)


@router.get("/artwork/{artwork_id}")
async def artwork(request: Request, artwork_id: str = PathParam(max_length=300), size: str = _SIZE):
    """An alternate poster, backdrop or still from the catalog's list (its artwork_id)."""
    return await _serve(request, lambda: artwork_picture(artwork_id, size), headers=_IMMUTABLE)


@router.get("/covers/{cover_id}")
async def book_cover(request: Request, cover_id: int = PathParam(ge=1, le=PG_INT32_MAX), size: str = _SIZE):
    """A book cover by its cover id: what a search result or a work's details show."""
    return await _serve(request, lambda: cover_picture(cover_id, size), headers=_BY_ID)


@router.get("/editions/{edition_id}")
async def edition_cover(request: Request, edition_id: int = PathParam(ge=1, le=PG_INT32_MAX), size: str = _SIZE):
    """An edition's cover."""
    return await _serve(request, lambda: edition_picture(edition_id, size), headers=_BY_ID)
