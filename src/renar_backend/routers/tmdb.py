#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:19:18.044778
Revised: 2026/12/08 18:38:13.703741

Proxy against TMDB so the API key never reaches clients.

HTTP transport + short in-memory cache live in tmdb_http.py; tracked
titles additionally get their raw payloads persisted through
tmdb_store.py, so detail pages survive TMDB outages and server restarts.
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import logging
import re
from dataclasses import dataclass
from pathlib import Path

import anyio
import httpx
from fastapi import APIRouter, Depends, HTTPException, Query, Request, status
from fastapi.responses import FileResponse, Response
from sqlalchemy.orm import Session, joinedload

from .. import site_settings
from ..catalog.titles import popular_local_titles, search_local_titles
from ..database import SessionLocal, get_db
from ..media.fetch_budget import FetchBudget, MissCache
from ..media.image_cache import store_external_image, stored_external_image
from ..models import LibraryEntry, MediaType, Title, User
from ..schemas import TmdbCreditsOut, TmdbDetailsOut, TmdbEpisodeOut, TmdbImageOut, TmdbResultOut
from ..tmdb.tmdb_http import (
    BACKDROP_BASE,
    IMAGE_BASE,
    POSTER_BASE,
    TMDB_KIND,
    http_client,
    image_http_client,
    tmdb_get,
)
from ..tmdb.tmdb_store import TMDB_LOCALE, TmdbFetch, cached_tmdb
from ..users.auth import get_current_user
from ..users.security import client_ip

router = APIRouter(prefix="/tmdb", tags=["tmdb"])
_log = logging.getLogger(__name__)

# tmdb_get raises these when TMDB itself is unreachable/misconfigured/erroring
# (as opposed to 404, which means TMDB reached us fine and genuinely has no
# such result) — only these warrant falling back to Renar's own catalog.
_TMDB_DOWN_STATUSES = {
    status.HTTP_502_BAD_GATEWAY,
    status.HTTP_503_SERVICE_UNAVAILABLE,
    status.HTTP_504_GATEWAY_TIMEOUT,
}

# image_proxy's own thread-pool budget, separate from the app-wide default
# (see main.py's lifespan). A poster-heavy grid can fire 90+ concurrent
# image requests in under a second — on the shared default limiter that was
# enough to starve out unrelated endpoints (e.g. /upcoming) queued behind
# the burst. Isolating it here means an image storm can only ever delay
# other images, never the rest of the API.
_image_limiter = anyio.CapacityLimiter(40)


def _locale_params(language: str) -> dict | None:
    locale = TMDB_LOCALE.get(language)
    return {"language": locale} if locale else None


def _poster_overrides(db: Session, user: User, media_type: str, *, tmdb_ids: set[int]) -> dict[int, str]:
    """tmdb_id -> custom poster URL for this premium user's library entries.

    Explore/Search/Trending otherwise build poster_url straight from TMDB's
    own poster_path, so a premium user's custom poster (set from the
    library/detail view, stored on LibraryEntry.custom_poster_image_id and
    never written back to the shared Title row) never showed up there.
    """
    if not user.is_premium or not tmdb_ids:
        return {}
    entries = (
        db.query(LibraryEntry)
        .join(Title, LibraryEntry.title_id == Title.id)
        .filter(
            LibraryEntry.user_id == user.id,
            Title.media_type == MediaType(media_type),
            Title.tmdb_id.in_(tmdb_ids),
            LibraryEntry.custom_poster_image_id.isnot(None),
        )
        .options(joinedload(LibraryEntry.title_ref), joinedload(LibraryEntry.custom_poster_image))
        .all()
    )
    return {e.title_ref.tmdb_id: e.custom_poster_url for e in entries}


def _map_results(raw: list[dict], limit: int = 20, poster_overrides: dict[int, str] | None = None) -> list[dict]:
    results = []
    for r in raw[:limit]:
        # movies use title/release_date, tv uses name/first_air_date
        title = r.get("title") or r.get("name")
        if title:
            results.append(_map_result(r, title, poster_overrides))
    return results


def _map_result(r: dict, title: str, poster_overrides: dict[int, str] | None) -> dict:
    date = r.get("release_date") or r.get("first_air_date") or ""
    return {
        "tmdb_id": r["id"],
        "title": title,
        "year": _year_text(date),
        "poster_url": _result_poster(r, poster_overrides),
        "overview": (r.get("overview") or "")[:300],
        "vote_average": round((r.get("vote_average") or 0) * 10),
        "vote_count": r.get("vote_count") or 0,
    }


def _result_poster(r: dict, poster_overrides: dict[int, str] | None) -> str | None:
    poster_url = f"{POSTER_BASE}{r['poster_path']}" if r.get("poster_path") else None
    if poster_overrides:
        poster_url = poster_overrides.get(r["id"], poster_url)
    return poster_url


def _map_local_titles(titles: list[Title], poster_overrides: dict[int, str] | None = None) -> list[dict]:
    """Shape Title rows into the same result contract _map_results produces,
    for the local-catalog fallback. No TMDB rating data lives on Title, so
    vote_average/vote_count are always empty here."""
    results = []
    for t in titles:
        poster_url = t.poster_url
        if poster_overrides:
            poster_url = poster_overrides.get(t.tmdb_id, poster_url)
        results.append({
            "tmdb_id": t.tmdb_id,
            "title": t.title,
            "year": t.year,
            "poster_url": poster_url,
            "overview": (t.overview or "")[:300],
            "vote_average": None,
            "vote_count": 0,
        })
    return results


def _check_tmdb_down(exc: HTTPException) -> None:
    """Re-raise unless TMDB itself is unreachable or erroring: only then does
    a request fall back to Renar's own catalog."""
    if exc.status_code not in _TMDB_DOWN_STATUSES:
        raise exc


def _local_response(db: Session, user: User, media_type: str, *, titles: list[Title]) -> list[dict]:
    overrides = _poster_overrides(db, user, media_type, tmdb_ids={t.tmdb_id for t in titles})
    return _map_local_titles(titles, poster_overrides=overrides)


def _tmdb_response(db: Session, user: User, media_type: str, *, shown: list[dict]) -> list[dict]:
    overrides = _poster_overrides(db, user, media_type, tmdb_ids={r["id"] for r in shown})
    return _map_results(shown, poster_overrides=overrides)


@dataclass(frozen=True)
class _SearchQuery:
    query: str
    media_type: str
    language: str


def _search_query(
    query: str = Query(min_length=1, max_length=200),
    media_type: str = Query(pattern="^(film|tv_show)$"),
    language: str = Query(default="en", pattern="^(en|gl|pt|es|eo)$"),
) -> _SearchQuery:
    return _SearchQuery(query, media_type, language)


@router.get("/search", response_model=list[TmdbResultOut])
def search_tmdb(
    params: _SearchQuery = Depends(_search_query),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    try:
        data = tmdb_get(
            f"/search/{TMDB_KIND[params.media_type]}",
            {"query": params.query, "include_adult": "false", **(_locale_params(params.language) or {})},
        )
    except HTTPException as exc:
        _check_tmdb_down(exc)
        _log.warning("TMDB search unreachable (%s), falling back to local catalog for %r", exc.detail, params.query)
        titles = search_local_titles(db, MediaType(params.media_type), params.query, limit=10)
        return _local_response(db, user, params.media_type, titles=titles)
    return _tmdb_response(db, user, params.media_type, shown=data.get("results", [])[:10])


@router.get("/trending", response_model=list[TmdbResultOut])
def trending_tmdb(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    language: str = Query(default="en", pattern="^(en|gl|pt|es|eo)$"),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    try:
        data = tmdb_get(f"/trending/{TMDB_KIND[media_type]}/week", _locale_params(language))
    except HTTPException as exc:
        _check_tmdb_down(exc)
        _log.warning("TMDB trending unreachable (%s), falling back to local catalog", exc.detail)
        return _local_response(db, user, media_type, titles=popular_local_titles(db, MediaType(media_type), limit=20))
    return _tmdb_response(db, user, media_type, shown=data.get("results", [])[:20])


@router.get("/popular", response_model=list[TmdbResultOut])
def popular_tmdb(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    language: str = Query(default="en", pattern="^(en|gl|pt|es|eo)$"),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    try:
        data = tmdb_get(f"/{TMDB_KIND[media_type]}/popular", _locale_params(language))
    except HTTPException as exc:
        _check_tmdb_down(exc)
        _log.warning("TMDB popular unreachable (%s), falling back to local catalog", exc.detail)
        return _local_response(db, user, media_type, titles=popular_local_titles(db, MediaType(media_type), limit=20))
    return _tmdb_response(db, user, media_type, shown=data.get("results", [])[:20])


def _year_text(value: str) -> int | None:
    """The year at the start of a TMDB "YYYY-MM-DD" date, or None."""
    return int(value[:4]) if len(value) >= 4 and value[:4].isdigit() else None


def _film_facts(data: dict) -> dict:
    return {
        "runtime": data.get("runtime") or None,
        "total_episodes": None,
        "total_seasons": None,
        "show_status": None,
        "last_air_year": None,
        "seasons": None,
    }


def _show_facts(data: dict) -> dict:
    return {
        "runtime": _show_runtime(data),
        "total_episodes": data.get("number_of_episodes"),
        "total_seasons": data.get("number_of_seasons"),
        "show_status": data.get("status") or None,
        "last_air_year": _year_text(data.get("last_air_date") or ""),
        "seasons": _seasons(data),
    }


def _show_runtime(data: dict) -> int | None:
    run_times = data.get("episode_run_time") or []
    runtime = round(sum(run_times) / len(run_times)) if run_times else None
    if runtime is None:
        runtime = (data.get("last_episode_to_air") or {}).get("runtime") or None
    return runtime


def _seasons(data: dict) -> list[dict]:
    return [
        {
            "season": s["season_number"],
            "name": s.get("name") or f"Season {s['season_number']}",
            "episode_count": s.get("episode_count") or 0,
            "air_date": s.get("air_date") or None,
        }
        for s in data.get("seasons", [])
        if s.get("season_number", 0) > 0  # skip "Specials"
    ]


def _map_details(media_type: str, tmdb_id: int, data: dict) -> dict:
    date = data.get("release_date") or data.get("first_air_date") or ""
    facts = _film_facts(data) if media_type == "film" else _show_facts(data)
    return (
        {
            "tmdb_id": tmdb_id,
            "year": _year_text(date),
            "runtime_minutes": facts["runtime"],
            "total_episodes": facts["total_episodes"],
            "total_seasons": facts["total_seasons"],
            "show_status": facts["show_status"],
            "last_air_year": facts["last_air_year"],
            "seasons": facts["seasons"],
            # movie release date / show first-air date, verbatim TMDB
            # "YYYY-MM-DD" — used to badge a not-yet-released title on the
            # frontend's title page (see TODO.md's "Not-yet-released
            # content" item). Distinct from `year` above, which is just the
            # first 4 digits and can't tell an already-aired title from one
            # premiering later this year.
            "release_date": date or None,
        }
        | _names_and_art(data)
        | _text_and_votes(data)
    )


def _names_and_art(data: dict) -> dict:
    return {
        "title": (data.get("title") or data.get("name") or "")[:300] or None,
        "original_title": (data.get("original_title") or data.get("original_name") or "")[:300] or None,
        "genres": [g["name"] for g in data.get("genres", [])],
        "poster_url": f"{POSTER_BASE}{data['poster_path']}" if data.get("poster_path") else None,
        "backdrop_url": f"{BACKDROP_BASE}{data['backdrop_path']}" if data.get("backdrop_path") else None,
    }


def _text_and_votes(data: dict) -> dict:
    return {
        "overview": (data.get("overview") or "")[:1000] or None,
        "tagline": (data.get("tagline") or "")[:500] or None,
        "vote_average": round((data.get("vote_average") or 0) * 10) or None,
        "vote_count": data.get("vote_count") or 0,
    }


@dataclass(frozen=True)
class _DetailsQuery:
    media_type: str
    tmdb_id: int
    language: str


def _details_query(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    tmdb_id: int = Query(ge=1),
    language: str = Query(default="en", pattern="^(en|gl|pt|es|eo)$"),
) -> _DetailsQuery:
    return _DetailsQuery(media_type, tmdb_id, language)


@router.get("/details", response_model=TmdbDetailsOut)
def details_tmdb(
    query: _DetailsQuery = Depends(_details_query),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    path = f"/{TMDB_KIND[query.media_type]}/{query.tmdb_id}"
    fetch = TmdbFetch("details", path, language=query.language)
    data = cached_tmdb(db, MediaType(query.media_type), query.tmdb_id, fetch=fetch)
    return _map_details(query.media_type, query.tmdb_id, data)


ALLOWED_IMAGE_SIZES = {"w92", "w154", "w185", "w300", "w342", "w500", "w780", "w1280", "original"}
# w1280 is backdrop/still-only upstream (not a poster bucket) but TMDB 404s on
# an unknown size regardless of image kind, so it's safe to allow globally —
# posters simply never request it. Used by the tap-to-zoom backdrop dialog
# (`open_zoom_dialog` in the frontend), which needs a size bigger than w780.
# TMDB image paths are immutable (a given /size/file never changes), so
# cached copies are kept forever: bytes in the content-addressed store,
# identity in the external_images table (each image fetched at most once).
_IMMUTABLE = {"Cache-Control": "public, max-age=31536000, immutable"}
_CTYPES = {".png": "image/png", ".webp": "image/webp"}
# TMDB's own names are plain words. Anything else (a "?" makes the rest a
# query string, a control character makes httpx refuse the URL) would let an
# anonymous caller store one image under endless keys.
_IMAGE_NAME = re.compile(r"[\w-]+\.(?:jpg|jpeg|png|webp)", re.ASCII)
# Images not cached yet that one IP may have fetched from TMDB in an hour: a
# first look through a big library stays well under it, a crawler walking
# TMDB's names into our store doesn't. Names TMDB 404s are asked once an hour.
IMAGE_FETCHES_PER_HOUR = 2000
_image_fetches = FetchBudget(IMAGE_FETCHES_PER_HOUR, window=3600)
_missing_images = MissCache(ttl=3600, size=4096)


def _fetch_and_store_image(size: str, filename: str, key: str) -> bytes:
    """Blocking body of image_proxy — run through `_image_limiter`, not the
    app-wide default pool (see its docstring)."""
    try:
        resp = image_http_client.get(f"{IMAGE_BASE}/{size}/{filename}")
    except httpx.HTTPError as exc:
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="Could not reach TMDB images") from exc
    if resp.status_code != 200:
        if resp.status_code == 404:
            _missing_images.add(key)
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    with SessionLocal() as db:
        store_external_image(db, "tmdb", key, data=resp.content)
    return resp.content


def _spend_a_fetch(request: Request) -> None:
    ip = client_ip(request)
    if ip in site_settings.snapshot().exempt_ips or _image_fetches.take(ip):
        return
    _log.warning("image fetch budget used up for %s", ip)
    raise HTTPException(
        status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail="Too many new images", headers={"Retry-After": "600"}
    )


@router.get("/image/{size}/{filename}")
async def image_proxy(size: str, filename: str, request: Request):
    """Serve TMDB posters/backdrops from our origin.

    Browsers sometimes cannot load image.tmdb.org directly (ISP blocks,
    filtering extensions), and <img> tags cannot send auth headers — so this
    endpoint is public but restricted to TMDB image files only.

    Deliberately does not take `db` via `Depends(get_db)`: that would keep a
    pooled connection checked out for the entire request, including the
    outbound TMDB fetch below (tens to hundreds of ms). A grid view loading
    dozens of never-before-seen posters at once would then be bottlenecked by
    the DB pool size (5 + 10 overflow) rather than actual network/CPU work.
    Each of the two short DB touches below opens and closes its own session.

    `async def` + explicit `anyio.to_thread.run_sync(..., limiter=_image_limiter)`
    for every blocking step (not just the outbound fetch) so this endpoint's
    concurrency is capped by its own limiter end to end, never by whichever
    thread happens to pick up the coroutine from the app-wide pool.
    """
    if size not in ALLOWED_IMAGE_SIZES or not _IMAGE_NAME.fullmatch(filename):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")

    ctype = _CTYPES.get(Path(filename).suffix, "image/jpeg")
    key = f"{size}/{filename}"

    def _read_cache() -> Path | None:
        with SessionLocal() as db:
            return stored_external_image(db, "tmdb", key)

    cached = await anyio.to_thread.run_sync(_read_cache, limiter=_image_limiter)
    if cached is not None:
        return FileResponse(cached, media_type=ctype, headers=_IMMUTABLE)

    if key in _missing_images:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    _spend_a_fetch(request)
    content = await anyio.to_thread.run_sync(_fetch_and_store_image, size, filename, key, limiter=_image_limiter)
    return Response(content, media_type=ctype, headers=_IMMUTABLE)


@router.get("/posters", response_model=list[TmdbImageOut])
def alternate_posters(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    tmdb_id: int = Query(ge=1),
    user: User = Depends(get_current_user),
):
    """Official alternate posters for a title — the curated source for the
    premium custom-poster picker. `url` (w500) is what gets stored;
    `preview_url` (w185) keeps the picker grid light."""
    data = tmdb_get(f"/{TMDB_KIND[media_type]}/{tmdb_id}/images", {"include_image_language": "en,null"})
    return [
        {
            "preview_url": f"{IMAGE_BASE}/w185{p['file_path']}",
            "url": f"{IMAGE_BASE}/w500{p['file_path']}",
        }
        for p in data.get("posters", [])[:40]
        if p.get("file_path")
    ]


@router.get("/backdrops", response_model=list[TmdbImageOut])
def alternate_backdrops(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    tmdb_id: int = Query(ge=1),
    user: User = Depends(get_current_user),
):
    """Official alternate backdrops for a title — the curated source for the
    premium custom-backdrop picker. `url` (w780) is what gets stored;
    `preview_url` (w300) keeps the picker grid light."""
    data = tmdb_get(f"/{TMDB_KIND[media_type]}/{tmdb_id}/images", {"include_image_language": "en,null"})
    return [
        {
            "preview_url": f"{IMAGE_BASE}/w300{b['file_path']}",
            "url": f"{IMAGE_BASE}/w780{b['file_path']}",
        }
        for b in data.get("backdrops", [])[:40]
        if b.get("file_path")
    ]


@router.get("/episode-stills", response_model=list[TmdbImageOut])
def alternate_episode_stills(
    tmdb_id: int = Query(ge=1),
    season: int = Query(ge=0),
    episode: int = Query(ge=1),
    user: User = Depends(get_current_user),
):
    """Official alternate stills for one episode — the curated source for
    the premium custom-episode-still picker. Same `url`/`preview_url` shape
    as /posters and /backdrops."""
    data = tmdb_get(
        f"/tv/{tmdb_id}/season/{season}/episode/{episode}/images",
        {"include_image_language": "en,null"},
    )
    return [
        {
            "preview_url": f"{IMAGE_BASE}/w300{s['file_path']}",
            "url": f"{IMAGE_BASE}/original{s['file_path']}",
        }
        for s in data.get("stills", [])[:40]
        if s.get("file_path")
    ]


# The same ceiling as an uploaded image (CustomPosterSet.image_b64's
# 8,000,000 base64 characters decode to 6 MB): TMDB's own images are far
# smaller, so this only stops a body that keeps coming.
POSTER_DOWNLOAD_MAX_BYTES = 6_000_000


def _read_capped(resp: httpx.Response) -> bytes:
    """The body, or 422 as soon as it passes POSTER_DOWNLOAD_MAX_BYTES: never
    held whole in memory first."""
    body = bytearray()
    for chunk in resp.iter_bytes():
        body += chunk
        if len(body) > POSTER_DOWNLOAD_MAX_BYTES:
            raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="That image is too large")
    return bytes(body)


def fetch_poster_bytes(url: str) -> bytes:
    """Download a TMDB image a user picked as their custom poster/backdrop
    (the URL prefix is validated by the CustomPosterSet schema), up to
    POSTER_DOWNLOAD_MAX_BYTES."""
    try:
        with http_client.stream("GET", url) as resp:
            if resp.status_code != 200:
                raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Poster not found on TMDB")
            return _read_capped(resp)
    except httpx.InvalidURL as exc:
        # Not an httpx.HTTPError subclass (it derives straight from Exception),
        # so the transport-failure handler below never caught it and a URL
        # httpx refuses to parse at all — e.g. one carrying a non-printable
        # ASCII character — escaped as an unhandled 500. CustomPosterSet now
        # rejects that shape up front; this stays as the guard for any other
        # caller of this helper. Fuzz-discovered.
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Not a usable TMDB image URL"
        ) from exc
    except httpx.HTTPError as exc:
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="Could not reach TMDB images") from exc


def _person(p: dict) -> dict:
    return {
        "name": p["name"],
        "profile_url": f"{IMAGE_BASE}/w185{p['profile_path']}" if p.get("profile_path") else None,
    }


def _cast(data: dict) -> list[dict]:
    return [
        {
            "name": c["name"],
            "character": c.get("character") or "",
            "profile_url": f"{IMAGE_BASE}/w185{c['profile_path']}" if c.get("profile_path") else None,
        }
        for c in data.get("cast", [])
    ]


def _crew(data: dict) -> list[dict]:
    # everyone else behind the camera, grouped by TMDB department so the
    # frontend can segregate the crew list (Writing, Camera, Editing, ...) —
    # director/creator already surfaces separately above, so excluded here
    return [
        {**_person(c), "character": c.get("job") or "", "department": c.get("department") or ""}
        for c in data.get("crew", [])
        if c.get("job") != "Director"
    ]


def _directors_of(db: Session, media_type: str, tmdb_id: int, *, data: dict) -> tuple[list[dict], str]:
    """The film's director, or the show's creators, with the role line naming them."""
    if media_type == "film":
        return [_person(c) for c in data.get("crew", []) if c.get("job") == "Director"], "Directed by"
    details = cached_tmdb(db, MediaType(media_type), tmdb_id, fetch=TmdbFetch("details", f"/tv/{tmdb_id}"))
    return [_person(p) for p in details.get("created_by", [])], "Created by"


@router.get("/credits", response_model=TmdbCreditsOut)
def credits_tmdb(
    media_type: str = Query(pattern="^(film|tv_show)$"),
    tmdb_id: int = Query(ge=1),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    kind = TMDB_KIND[media_type]
    data = cached_tmdb(db, MediaType(media_type), tmdb_id, fetch=TmdbFetch("credits", f"/{kind}/{tmdb_id}/credits"))
    directors, role = _directors_of(db, media_type, tmdb_id, data=data)
    return {"cast": _cast(data), "crew": _crew(data), "directors": directors, "director_role": role}


def _guest_stars(episode: dict) -> list[dict]:
    return [
        {
            "name": g["name"],
            "character": g.get("character") or "",
            "profile_url": (f"{IMAGE_BASE}/w185{g['profile_path']}" if g.get("profile_path") else None),
        }
        for g in episode.get("guest_stars", [])[:12]
    ]


def _map_episode(season_number: int, e: dict) -> dict:
    return {
        "season": season_number,
        "episode": e["episode_number"],
        "name": e.get("name") or f"Episode {e['episode_number']}",
        "air_date": e.get("air_date"),
        "runtime": e.get("runtime"),
        "overview": e.get("overview") or "",
        "still_url": (f"{IMAGE_BASE}/w300{e['still_path']}" if e.get("still_path") else None),
        "vote_average": round((e.get("vote_average") or 0) * 10) or None,
        "vote_count": e.get("vote_count") or 0,
        "guest_stars": _guest_stars(e),
    }


@dataclass(frozen=True)
class _SeasonQuery:
    tmdb_id: int
    season_number: int
    language: str


def _season_query(
    tmdb_id: int = Query(ge=1),
    season_number: int = Query(ge=0),
    language: str = Query(default="en", pattern="^(en|gl|pt|es|eo)$"),
) -> _SeasonQuery:
    return _SeasonQuery(tmdb_id, season_number, language)


@router.get("/season", response_model=list[TmdbEpisodeOut])
def season_tmdb(
    query: _SeasonQuery = Depends(_season_query),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    path = f"/tv/{query.tmdb_id}/season/{query.season_number}"
    fetch = TmdbFetch("season", path, season=query.season_number, language=query.language)
    data = cached_tmdb(db, MediaType.tv_show, query.tmdb_id, fetch=fetch)
    return [_map_episode(query.season_number, e) for e in data.get("episodes", [])]
