#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.057510
Revised: 2026/12/23 13:09:27.128904

Where each catalog picture lives (item 85): given a Renar id (or an artwork
id) and a size, the picture's place in the image store and how to fetch it
from its catalog on a miss. ``routers/catalog_images.py`` serves the result.
A picture the catalog doesn't have raises PictureMissing or a 404.
"""

import logging
import re
from collections.abc import Callable
from dataclasses import dataclass

import httpx
from fastapi import HTTPException, status

from ..catalog.title_ids import resolve_title
from ..database import RequestSessionLocal
from ..http_body import IMAGE_MAX_BYTES, BodyTooLarge, read_capped
from ..image_urls import TMDB_STORED_PICTURE, artwork_path_of
from ..models import Edition, MediaType, Person
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound, OpenLibraryUnavailable
from ..schemas.common import POSTER_URL_MAX, PUBLIC_COVER, STORED_COVER
from ..tmdb.tmdb_http import IMAGE_BASE, image_http_client
from ..tmdb.tmdb_store import TmdbFetch, cached_tmdb, stored_copy_is_usable

_log = logging.getLogger(__name__)

ALLOWED_IMAGE_SIZES = {"w92", "w154", "w185", "w300", "w342", "w500", "w780", "w1280", "original"}
# Open Library's covers come about 40 (S), 180 (M) and up to 500 (L) pixels wide. A cover is never handed out
# narrower than the size asked for, so S is never used, and any size wider than M gets L.
_MEDIUM_COVER_SIZES = {"w92", "w154", "w185"}
# A catalog's own file names are plain words; anything else would let an
# anonymous caller store one picture under endless keys.
_TMDB_FILE = re.compile(r"/[\w-]{1,200}\.(?:jpg|jpeg|png|webp)", re.ASCII)
_TVDB_STORED = re.compile(r"https://artworks\.thetvdb\.com/\S{1,400}", re.ASCII)


class PictureMissing(Exception):
    """The catalog has no such picture: a 404, remembered for an hour."""


class PictureUnavailable(Exception):
    """The catalog failed to answer (a server error): a 404 now, asked again next time."""


@dataclass(frozen=True)
class Picture:
    """A picture's place in the image store and how to fetch it on a miss.
    ``fetch`` blocks and raises PictureMissing when the catalog has no picture."""

    store: str
    key: str
    fetch: Callable[[], bytes]


def _not_found() -> HTTPException:
    return HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")


def check_size(size: str) -> None:
    if size not in ALLOWED_IMAGE_SIZES:
        raise _not_found()


def _picture_bytes(resp: httpx.Response, url: str) -> bytes:
    if resp.status_code == 404:
        raise PictureMissing(url)
    if resp.status_code != 200:
        _log.warning("picture %s answered %d", url, resp.status_code)
        raise PictureUnavailable(url)
    try:
        return read_capped(resp)
    except BodyTooLarge:  # a file of the catalog's that size is not a picture we keep: remembered as missing
        _log.warning("picture %s is over %d bytes; not stored", url, IMAGE_MAX_BYTES)
        raise PictureMissing(url) from None


def _download(url: str) -> bytes:
    """A catalog picture's bytes, streamed and capped at IMAGE_MAX_BYTES."""
    try:
        with image_http_client.stream("GET", url) as resp:
            return _picture_bytes(resp, url)
    except httpx.HTTPError as exc:
        _log.warning("picture %s could not be fetched: %r", url, exc)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="The image catalog is unavailable") from exc


def _tmdb_picture(size: str, path: str) -> Picture:
    """A TMDB picture at ``size``; ``path`` is TMDB's own file path ("/abc.jpg")."""
    check_size(size)
    if _TMDB_FILE.fullmatch(path) is None:
        raise _not_found()
    url = f"{IMAGE_BASE}/{size}{path}"
    return Picture("tmdb", f"{size}{path}", lambda: _download(url))


def _cover_letter(size: str) -> str:
    """The Open Library size letter that fits a requested size."""
    check_size(size)
    return "M" if size in _MEDIUM_COVER_SIZES else "L"


def _cover_bytes(cover_id: int, letter: str) -> bytes:
    try:
        return openlibrary_api.cover(cover_id, letter)
    except OpenLibraryNotFound as exc:
        raise PictureMissing(str(cover_id)) from exc
    except OpenLibraryUnavailable as exc:  # a server error: asked again next time, not remembered as missing
        raise PictureUnavailable(str(cover_id)) from exc
    except BodyTooLarge:  # as _picture_bytes: too large to keep, remembered as missing
        _log.warning("cover %s is over %d bytes; not stored", cover_id, IMAGE_MAX_BYTES)
        raise PictureMissing(str(cover_id)) from None


def cover_picture(cover_id: int, size: str) -> Picture:
    letter = _cover_letter(size)
    return Picture("openlibrary", f"{cover_id}-{letter}", lambda: _cover_bytes(cover_id, letter))


def _stored_picture(stored: str | None, size: str) -> Picture:
    """The picture a title stores as its poster or backdrop, at ``size``. A
    stored value is a catalog URL, or an Open Library cover in its storage format."""
    if stored is None:
        raise _not_found()
    if match := TMDB_STORED_PICTURE.fullmatch(stored):
        return _tmdb_picture(size, match.group(1))
    if match := (STORED_COVER.fullmatch(stored) or PUBLIC_COVER.fullmatch(stored)):
        return cover_picture(int(match.group(1)), size)
    # the URL is the image store's key, so one past its length is never stored (a stored value from before
    # the poster check was made is a 404 rather than a failed store)
    if _TVDB_STORED.fullmatch(stored) and len(stored) <= POSTER_URL_MAX:
        return Picture("tvdb", stored, lambda: _download(stored))
    raise _not_found()


def title_picture(title_id: int, kind: str, size: str) -> Picture:
    """A title's poster or backdrop (``kind``), by Renar title id."""
    with RequestSessionLocal() as db:
        title = resolve_title(db, title_id)
        return _stored_picture(title.poster_url if kind == "poster" else title.backdrop_url, size)


@dataclass(frozen=True)
class EpisodeRef:
    """One episode of a series: its Renar title id, season and episode number."""

    title_id: int
    season: int
    episode: int


def still_picture(ref: EpisodeRef, *, size: str, on_fetch: Callable[[], None]) -> Picture:
    """One episode's still of a series; TMDB's season payload names the file.
    ``on_fetch`` is called before the season payload is asked of TMDB, and not
    when the stored copy is usable (the budget is spent only on upstream calls).
    A size Renar doesn't serve is refused first: no budget, no upstream call."""
    check_size(size)
    with RequestSessionLocal() as db:
        title = resolve_title(db, ref.title_id)
        if title.media_type != MediaType.tv_show or title.tmdb_id is None:
            raise _not_found()
        fetch = TmdbFetch("season", f"/tv/{title.tmdb_id}/season/{ref.season}", season=ref.season, language="en")
        if not stored_copy_is_usable(db, MediaType.tv_show, title.tmdb_id, fetch=fetch):
            on_fetch()
        data = cached_tmdb(db, MediaType.tv_show, title.tmdb_id, fetch=fetch)
    episodes = data.get("episodes") if isinstance(data, dict) else None
    still = next(
        (
            e.get("still_path")
            for e in (episodes if isinstance(episodes, list) else [])
            if isinstance(e, dict) and e.get("episode_number") == ref.episode
        ),
        None,
    )
    if not isinstance(still, str):
        still = None
    if not still:
        raise _not_found()
    return _tmdb_picture(size, still)


def person_picture(person_id: int, size: str) -> Picture:
    with RequestSessionLocal() as db:
        person = db.get(Person, person_id)
        if person is None or not person.profile_path:
            raise _not_found()
        return _tmdb_picture(size, person.profile_path)


def artwork_picture(artwork_id: str, size: str) -> Picture:
    path = artwork_path_of(artwork_id)
    if path is None:
        raise _not_found()
    return _tmdb_picture(size, path)


def edition_picture(edition_id: int, size: str) -> Picture:
    with RequestSessionLocal() as db:
        edition = db.get(Edition, edition_id)
        if edition is None or edition.cover_id is None:
            raise _not_found()
        return cover_picture(edition.cover_id, size)


def artwork_source_url(artwork_id: str, size: str) -> str | None:
    """The catalog URL of an artwork at ``size``, kept with the image downloaded
    from it so the picker can show it; None for an id that names no picture."""
    path = artwork_path_of(artwork_id)
    return f"{IMAGE_BASE}/{size}{path}" if path else None


def download_artwork(artwork_id: str, size: str) -> bytes:
    """The bytes of an alternate picture a user picked as a custom poster,
    backdrop or still: the artwork id names the file, ``size`` the copy."""
    check_size(size)
    path = artwork_path_of(artwork_id)
    if path is None or _TMDB_FILE.fullmatch(path) is None:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Not a catalog picture")
    url = f"{IMAGE_BASE}/{size}{path}"
    try:
        with image_http_client.stream("GET", url) as resp:
            if resp.status_code != 200:
                _log.warning("artwork %s answered %d", url, resp.status_code)
                raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
            return read_capped(resp)
    except BodyTooLarge:
        _log.info("artwork %s is over %d bytes; refused", url, IMAGE_MAX_BYTES)
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="That image is too large"
        ) from None
    except httpx.HTTPError as exc:
        _log.warning("artwork %s could not be fetched: %r", url, exc)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="The image catalog is unavailable") from exc
