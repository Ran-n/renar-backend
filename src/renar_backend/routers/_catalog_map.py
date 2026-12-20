#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.039825
Revised: 2026/12/20 21:49:11.324856

Film and series payloads from TMDB, mapped to the catalog's answer dicts
(item 85). The dicts still carry the catalog's own keys (``tmdb_id``,
``profile_path``, raw TMDB picture URLs): the routers turn them into public
answers, where every id is a Renar id and every picture a /images/ URL.
"""

import logging
from collections.abc import Iterator
from contextlib import contextmanager

from fastapi import HTTPException, status

from ..constants import FILM_CATALOG_UNAVAILABLE
from ..schemas import PG_INT32_MAX
from ..tmdb.tmdb_http import BACKDROP_BASE, POSTER_BASE

_log = logging.getLogger(__name__)
_GUEST_LIMIT = 12
_RESULT_OVERVIEW = 300


@contextmanager
def malformed_is_unavailable(what: str) -> Iterator[None]:
    """Reads TMDB's ``what`` answer: a payload whose shape the mapping can't read
    is the catalog's Unavailable answer (logged, a 502), never a 500."""
    try:
        yield
    except (AttributeError, KeyError, TypeError, ValueError) as exc:
        _log.warning("TMDB sent a malformed %s answer: %r", what, exc)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE) from exc


def year_text(value: str) -> int | None:
    """The year at the start of a TMDB "YYYY-MM-DD" date, or None."""
    return int(value[:4]) if len(value) >= 4 and value[:4].isdigit() else None


def _checked_result_key(value: object) -> int:
    """A result's TMDB id, which the title stubs store as a 32-bit integer; anything else is a malformed answer."""
    if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= PG_INT32_MAX:
        raise ValueError(f"TMDB result with a malformed id: {value!r}")
    return value


def _checked_text(value: object, what: str) -> str:
    """A result's text field, which must be text when present; anything else is a malformed answer."""
    if not isinstance(value, str):
        raise ValueError(f"TMDB result with a malformed {what}: {value!r}")
    return value


def map_results(raw: list[dict], limit: int = 20) -> list[dict]:
    """Search, trending and popular entries: films carry title/release_date,
    series name/first_air_date. Entries with no name are dropped; a name, overview
    that is not text or an id that is not a 32-bit whole number is a malformed
    answer (ValueError)."""
    results = []
    for r in raw[:limit]:
        title = r.get("title") or r.get("name")
        if title:
            date = r.get("release_date") or r.get("first_air_date") or ""
            results.append({
                "tmdb_id": _checked_result_key(r["id"]),
                "title": _checked_text(title, "name"),
                "year": year_text(date),
                "poster_url": f"{POSTER_BASE}{r['poster_path']}" if r.get("poster_path") else None,
                "overview": _checked_text(r.get("overview") or "", "overview")[:_RESULT_OVERVIEW],
                **_votes(r),
            })
    return results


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
        "last_air_year": year_text(data.get("last_air_date") or ""),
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


def map_details(media_type: str, tmdb_id: int, data: dict) -> dict:
    """A film's or series' detail page, the catalog's keys. ``release_date`` is
    the verbatim TMDB date: distinct from ``year``, it tells an aired title from
    one premiering later this year (the "not yet released" badge)."""
    date = data.get("release_date") or data.get("first_air_date") or ""
    facts = _film_facts(data) if media_type == "film" else _show_facts(data)
    return (
        {
            "tmdb_id": tmdb_id,
            "year": year_text(date),
            "runtime_minutes": facts["runtime"],
            "total_episodes": facts["total_episodes"],
            "total_seasons": facts["total_seasons"],
            "show_status": facts["show_status"],
            "last_air_year": facts["last_air_year"],
            "seasons": facts["seasons"],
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
        **_votes(data),
    }


def _votes(data: dict) -> dict:
    """TMDB's 0-10 average on our 1-100 scale, None for a title nobody voted on. Anything but a number is no grade."""
    average, count = (
        value if isinstance(value, int | float) and not isinstance(value, bool) else 0
        for value in (data.get("vote_average"), data.get("vote_count"))
    )
    return {"vote_average": round(average * 10) or None, "vote_count": int(count)}


def directors_of(data: dict) -> list[dict]:
    """The film's director entries of a credits payload."""
    return [c for c in data.get("crew", []) if c.get("job") == "Director"]


def credit_person(person: dict) -> dict:
    """A credit's person in TMDB's own keys (``id`` is the TMDB person id)."""
    return {"id": person.get("id"), "name": person["name"], "profile_path": person.get("profile_path")}


def cast_of(data: dict) -> list[dict]:
    return [{**credit_person(c), "character": c.get("character") or ""} for c in data.get("cast", [])]


def crew_of(data: dict) -> list[dict]:
    """Everyone behind the camera except the director, with the TMDB department
    and job (the character slot holds the job)."""
    return [
        {**credit_person(c), "character": c.get("job") or "", "department": c.get("department") or ""}
        for c in data.get("crew", [])
        if c.get("job") != "Director"
    ]


def guest_stars_of(episode: dict) -> list[dict]:
    return [
        {**credit_person(g), "character": g.get("character") or ""}
        for g in episode.get("guest_stars", [])[:_GUEST_LIMIT]
    ]


def map_episode(season_number: int, episode: dict) -> dict:
    """One episode of a season: ``still`` is the TMDB still's path (the image
    route's source), ``guest_stars`` carry their TMDB ids."""
    return {
        "season": season_number,
        "episode": episode["episode_number"],
        "name": episode.get("name") or f"Episode {episode['episode_number']}",
        "air_date": episode.get("air_date"),
        "runtime": episode.get("runtime"),
        "overview": episode.get("overview") or "",
        "still": episode.get("still_path") or None,
        "vote_average": round((episode.get("vote_average") or 0) * 10) or None,
        "vote_count": episode.get("vote_count") or 0,
        "guest_stars": guest_stars_of(episode),
    }
