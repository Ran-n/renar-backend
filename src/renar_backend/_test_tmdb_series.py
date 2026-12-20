#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 17:54:03.938994
Revised: 2026/12/20 17:56:47.393460

Test-only fictional series for the fake catalog (_test_tmdb.py): "Larkhollow", two seasons of invented episodes
with their stills, alternate posters and backdrops, an invented cast and director, and three invented streaming
services. Nothing here is a real title, person or service; every picture is the deterministic PNG of its path
(_test_images.png_bytes). Installed only with ITEST_FAKE_TMDB=1; the production app never loads this module.
"""

from datetime import date, timedelta

import httpx

SHOW_ID = 900302
SEASON_SIZES = {1: 10, 2: 8}
SEASON_START = {1: date(2001, 1, 14), 2: date(2002, 1, 6)}
EPISODE_NAMES = {
    1: [
        "The Quiet Bell",
        "Salt on the Stair",
        "Lantern Week",
        "A Debt of Clocks",
        "The Long Shadow",
        "Wet Ink",
        "Three Hats",
        "The Orchard Gate",
        "Night Shift",
        "Ash Wednesday",
    ],
    2: [
        "Hollow Tide",
        "Painted Door",
        "Forty Steps",
        "Winter Map",
        "Glass Hive",
        "Borrowed Name",
        "Final Chime",
        "Morning Ledger",
    ],
}
PROVIDERS = [
    {
        "provider_id": 9001,
        "provider_name": "Fixture Stream",
        "logo_path": "/fixture-stream-logo.png",
        "display_priority": 1,
    },
    {
        "provider_id": 9002,
        "provider_name": "Fixture Cinema Pass",
        "logo_path": "/fixture-cinema-logo.png",
        "display_priority": 2,
    },
    {
        "provider_id": 9003,
        "provider_name": "Fixture Video Hub",
        "logo_path": "/fixture-hub-logo.png",
        "display_priority": 3,
    },
    # the same service under a second id, as TMDB lists some: the app shows one
    {
        "provider_id": 9004,
        "provider_name": "Fixture Stream",
        "logo_path": "/fixture-stream-logo.png",
        "display_priority": 4,
    },
    *(
        {
            "provider_id": 9004 + number,
            "provider_name": f"Fixture Channel {number}",
            "logo_path": "/fixture-hub-logo.png" if number % 2 else "/fixture-cinema-logo.png",
            "display_priority": 4 + number,
        }
        for number in range(1, 9)
    ),
]
# Each invented service's logo colour: vivid, so a chip showing the logo reads as a logo, not the grey fallback.
LOGO_COLOURS = {
    "/fixture-stream-logo.png": (220, 60, 40),
    "/fixture-cinema-logo.png": (40, 140, 220),
    "/fixture-hub-logo.png": (60, 200, 90),
}
POSTERS = ["/larkhollow.png", "/larkhollow-poster-2.png", "/larkhollow-poster-3.png"]
BACKDROPS = ["/larkhollow-backdrop.png", "/larkhollow-backdrop-2.png"]
_CAST = [
    {"id": 900511, "name": "Fixture Actor One", "character": "Mara Vale", "profile_path": None, "order": 0},
    {"id": 900512, "name": "Fixture Actor Two", "character": "Tobin Reed", "profile_path": None, "order": 1},
    {"id": 900513, "name": "Fixture Actor Three", "character": "Ilse Marr", "profile_path": None, "order": 2},
]
_CREW = [
    {"id": 900521, "name": "Fixture Director", "job": "Director", "department": "Directing", "profile_path": None},
]


def _still(season: int, number: int) -> str:
    return f"/larkhollow-s{season}e{number}.png"


def _episode(season: int, number: int) -> dict:
    aired = SEASON_START[season] + timedelta(days=7 * (number - 1))
    return {
        "id": 9003000 + season * 100 + number,
        "episode_number": number,
        "season_number": season,
        "name": EPISODE_NAMES[season][number - 1],
        "overview": f"Fixture episode {number} of season {season} of Larkhollow.",
        "air_date": aired.isoformat(),
        "runtime": 44,
        "still_path": _still(season, number),
        "vote_average": 7.2,
        "vote_count": 40,
        "guest_stars": [],
        "crew": [],
    }


def _season_summary(season: int) -> dict:
    return {
        "id": 9003100 + season,
        "season_number": season,
        "episode_count": SEASON_SIZES[season],
        "name": f"Season {season}",
        "air_date": SEASON_START[season].isoformat(),
        "poster_path": None,
    }


def _last_aired() -> dict:
    last = max(SEASON_SIZES)
    episode = _episode(last, SEASON_SIZES[last])
    return {key: episode[key] for key in ("air_date", "episode_number", "season_number", "name", "runtime")}


def _picture(path: str) -> dict:
    return {"file_path": path, "width": 1280, "height": 720, "iso_639_1": None, "vote_average": 6.0, "vote_count": 3}


RECORD = {
    "title": "Larkhollow (fixture series)",
    "original_title": "Larkhollow (fixture series)",
    "first_air_date": SEASON_START[1].isoformat(),
    "episode_run_time": [44],
    "number_of_episodes": sum(SEASON_SIZES.values()),
    "number_of_seasons": len(SEASON_SIZES),
    "overview": "A fictional fixture series about a village that keeps its own clocks.",
    "poster_path": POSTERS[0],
    "backdrop_path": BACKDROPS[0],
    "genres": ["Mystery"],
    "wikidata_id": "Q900302",
    "imdb_id": "tt9000302",
    "listed": False,  # found by search only: the trending and popular lists keep their fixed screens
    "cast": _CAST,
    "crew": _CREW,
    "details": {
        "status": "Ended",
        "seasons": [_season_summary(season) for season in SEASON_SIZES],
        "last_episode_to_air": _last_aired(),
    },
    "images": {
        "posters": [_picture(path) for path in POSTERS],
        "backdrops": [_picture(path) for path in BACKDROPS],
        "logos": [],
    },
}


def _season_body(season: int) -> dict:
    return {
        "_id": f"fixture-larkhollow-season-{season}",
        "id": 9003100 + season,
        "season_number": season,
        "name": f"Season {season}",
        "overview": f"Fixture season {season} of Larkhollow.",
        "air_date": SEASON_START[season].isoformat(),
        "poster_path": None,
        "episodes": [_episode(season, number) for number in range(1, SEASON_SIZES[season] + 1)],
    }


def _episode_images(season: int, number: int) -> dict:
    stills = [f"/larkhollow-s{season}e{number}-alt.png", f"/larkhollow-s{season}e{number}-alt2.png"]
    return {"id": 9003000 + season * 100 + number, "stills": [_picture(path) for path in stills]}


def _season_number(text: str) -> int | None:
    return int(text) if text.isdigit() and int(text) in SEASON_SIZES else None


def _episode_number(season: int, text: str) -> int | None:
    return int(text) if text.isdigit() and 1 <= int(text) <= SEASON_SIZES[season] else None


def season_route(tail: str) -> httpx.Response | None:
    """The season and episode-still answers of the fixed series; None for any other path of it."""
    parts = tail.split("/")
    if len(parts) >= 2 and parts[0] == "season":
        season = _season_number(parts[1])
        if season is None:
            return None
        if len(parts) == 2:
            return httpx.Response(200, json=_season_body(season))
        if len(parts) == 5 and parts[2] == "episode" and parts[4] == "images":
            number = _episode_number(season, parts[3])
            return None if number is None else httpx.Response(200, json=_episode_images(season, number))
    return None


def pictures() -> frozenset[str]:
    """Every picture path the fixed series and its services answer, for the image route."""
    stills = {_still(s, n) for s in SEASON_SIZES for n in range(1, SEASON_SIZES[s] + 1)}
    alternates = {
        f"/larkhollow-s{s}e{n}{tag}.png"
        for s in SEASON_SIZES
        for n in range(1, SEASON_SIZES[s] + 1)
        for tag in ("-alt", "-alt2")
    }
    logos = {provider["logo_path"] for provider in PROVIDERS}
    return frozenset(stills | alternates | logos | set(POSTERS) | set(BACKDROPS))


def providers_body() -> dict:
    """TMDB's watch-provider list (movie and series answer the same invented services)."""
    return {"results": PROVIDERS}
