#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/15 08:07:24.973437

Fetch + shape TheTVDB v4 data for the import fallback path: a series'
extended record (name/aliases/poster/overview/status) and its full episode
list. Deliberately thin — TVDB here is a stopgap for a show TMDB hasn't
matched yet, not a general catalog source (tmdb_store.py is that); once
TMDB resolves, its data always wins (see catalog/titles.py's
backfill_title_tmdb_id, which never touches a Title once tmdb_id is set).
"""

import logging
from datetime import date

from sqlalchemy.orm import Session

from ..catalog.runtime import positive_minutes
from ..models import Title
from ..schemas.common import POSTER_URL_MAX
from ..tmdb.tmdb_episodes import upsert_episodes
from .tvdb_http import tvdb_get

_log = logging.getLogger(__name__)


_MAX_SERIES_ID_DIGITS = 10
_MAX_SERIES_ID = 2**31 - 1


def series_id_text(value: object) -> str | None:
    """A TVDB series id as the text a request puts in its path: ASCII digits
    within what an id column holds, else None. Ids from a file are checked
    here before any lookup, since they reach the URL unchanged."""
    if not (isinstance(value, str) and value.isascii() and value.isdigit() and len(value) <= _MAX_SERIES_ID_DIGITS):
        return None
    return value if 1 <= int(value) <= _MAX_SERIES_ID else None


def fetch_series_extended(tvdb_id: str) -> dict | None:
    """Raw SeriesExtendedRecord for one TVDB series id, or None if TVDB has
    nothing (not configured, not found, or unreachable) or the id is not one."""
    if series_id_text(tvdb_id) is None:
        return None
    return tvdb_get(f"/series/{tvdb_id}/extended")


# Each name tried costs one TMDB search call (up to 3 attempts apiece,
# under tmdb_get's retry/backoff), so this is a real cost cap, not an
# arbitrary one — a show with an unusually long regional-name list
# shouldn't be able to turn one unmatched row into dozens of HTTP calls
# during an 8-worker import batch. 12 comfortably covers the common case
# (most shows carry a handful of aliases) while still bounding the tail.
_MAX_NAME_CANDIDATES = 12
_LATEST_YEAR = 2100  # as LibraryEntryCreate.year
_ARTWORK_HOST = "https://artworks.thetvdb.com/"  # the only host a stored TVDB poster is served from


def series_names(data: dict) -> list[str]:
    """Primary name + aliases from an extended record — candidate titles
    for retrying a TMDB search (the pre-existing use of TVDB, before it
    also became a fallback identity in its own right)."""
    names = [data["name"]] if isinstance(data.get("name"), str) and data["name"] else []
    aliases = data.get("aliases")
    for alias in aliases if isinstance(aliases, list) else []:
        name = alias.get("name") if isinstance(alias, dict) else alias
        if isinstance(name, str) and name and name not in names:
            names.append(name)
    return names[:_MAX_NAME_CANDIDATES]


def series_summary(tvdb_id: str, data: dict) -> dict:
    """Map an extended record to the shape find_or_create_title/
    backfill_title_tvdb_id expect — one tier down from routers/_catalog_map.py's
    map_details (TVDB's base fields carry no genre list)."""
    return {
        "tvdb_id": int(tvdb_id),
        "name": _clean(data.get("name")),
        "poster_url": _poster(data.get("image")),
        "overview": _clean(data.get("overview"), 2000),
        "show_status": _clean(_status_name(data.get("status")), 30),
        "runtime_minutes": positive_minutes(data.get("averageRuntime")),
        "year": _year_of(data.get("year")),
    }


def _poster(value) -> str | None:
    """TheTVDB's poster URL, kept only on its artwork host and within the
    stored key's length: anything else could never be served from the image
    store, and a longer one would not fit the title's column."""
    if isinstance(value, str) and value.startswith(_ARTWORK_HOST) and len(value) <= POSTER_URL_MAX:
        return value
    return None


def _status_name(status) -> str | None:
    return status.get("name") if isinstance(status, dict) else None


def _clean(value, limit: int | None = None) -> str | None:
    """Stripped text, cut to `limit` characters; blank or not text becomes None."""
    return value.strip()[:limit] or None if isinstance(value, str) else None


def _year_of(raw: str | int | None) -> int | None:
    """A plausible year (the title's column takes any int4; TVDB's is a film's
    or show's, never past 2100), else None."""
    text = str(raw) if raw and not isinstance(raw, bool) else ""
    if not (text.isascii() and text.isdigit()) or len(text) > 4:  # "²" is a digit to isdigit
        return None
    year = int(text)
    return year if 1 <= year <= _LATEST_YEAR else None


def fetch_series_episodes(tvdb_id: str) -> list[dict]:
    """Every episode TVDB has for one series, in its default season order.

    Only the first page is fetched — TVDB paginates this endpoint (a few
    hundred rows per page), and fetching every page for a handful of
    unmatched shows per import isn't worth the extra round trips. A show
    large enough to need page 2 still gets its early seasons tracked
    instead of none, and picks up the rest once TMDB resolves.
    """
    if series_id_text(tvdb_id) is None:
        return []
    data = tvdb_get(f"/series/{tvdb_id}/episodes/default", params={"page": 0})
    if not data:
        return []
    episodes = []
    listed = data.get("episodes")
    for e in listed if isinstance(listed, list) else []:
        if not isinstance(e, dict):
            continue
        season, number = _whole(e.get("seasonNumber")), _whole(e.get("number"))
        if season is None or number is None:
            continue
        episodes.append({
            "season": season,
            "episode_number": number,
            "name": _clean(e.get("name"), 300),
            "air_date": e.get("aired") or None,
            "runtime": e.get("runtime"),
        })
    return episodes


def _whole(value) -> int | None:
    """A season or episode number that fits the column, else None."""
    if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= _MAX_SERIES_ID:
        return None
    return value


def _air_date(raw: str | None) -> date | None:
    if not raw or not isinstance(raw, str):
        return None
    try:
        return date.fromisoformat(raw)
    except ValueError:
        _log.warning("malformed TVDB air date %r; the episode gets none", raw)
        return None


def sync_tvdb_episodes(db: Session, title: Title, episodes: list[dict]) -> None:
    """Upsert Episode rows from fetch_series_episodes' output, keyed the
    same (title_id, season, episode_number) way tmdb_episodes.sync_episodes
    is — so these rows are transparently overwritten in place once TMDB
    resolves and sync_show_episodes takes over syncing this title."""
    upsert_episodes(
        db,
        title.id,
        [
            {
                "season": e["season"],
                "episode_number": e["episode_number"],
                "name": e["name"],
                "air_date": _air_date(e.get("air_date")),
                "runtime_minutes": positive_minutes(e.get("runtime")),
            }
            for e in episodes
        ],
    )
