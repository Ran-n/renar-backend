#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 14:46:52.430353
Revised: 2026/12/20 21:49:11.263247


Test-only TMDB answers for the opt-in test server (_test_server.py, TODO 65): one film and one series
based on the fixed books of _test_upstreams.py, with their Wikidata ids, so a book's page and a screen's
page can show each other offline. The seam is tmdb_http's own httpx clients, so the real TMDB mapping
(tmdb/tmdb_store.py) runs on these answers. Every request is recorded, so an end-to-end test can prove a
book's page asks TMDB for nothing. Installed only when the test server gets ITEST_FAKE_TMDB=1; the production
app never loads this module. Nothing here is a real record.
"""

import httpx
from fastapi import FastAPI

from . import _test_tmdb_series as series
from ._test_images import png_bytes
from .tmdb import tmdb_http


def _picture(path: str) -> dict:
    return {"file_path": path, "width": 1280, "height": 720, "iso_639_1": None, "vote_average": 6.0, "vote_count": 3}


# Fixed screens. ``based_on`` names the Open Library work each one is based on (see _test_wikidata.SCREEN_LINKS).
MOVIES = {
    900101: {
        "title": "Pride & Prejudice (fixture film)",
        "original_title": "Pride & Prejudice (fixture film)",
        "release_date": "2005-09-16",
        "runtime": 127,
        "overview": "A fixture film made from the fixture novel Pride and Prejudice.",
        "poster_path": "/pride-film.png",
        "backdrop_path": "/pride-film-backdrop.png",
        "genres": ["Drama", "Romance"],
        "wikidata_id": "Q900101",
        "imdb_id": "tt9000101",
        "images": {
            "posters": [_picture(p) for p in ("/pride-film.png", "/pride-film-alt.png", "/pride-film-alt2.png")],
            "backdrops": [_picture(p) for p in ("/pride-film-backdrop.png", "/pride-film-backdrop-alt.png")],
            "logos": [],
        },
    },
}
SERIES = {
    900301: {
        "title": "Pride and Prejudice (fixture series)",
        "original_title": "Pride and Prejudice (fixture series)",
        "first_air_date": "1995-09-24",
        "episode_run_time": [50],
        "number_of_episodes": 6,
        "number_of_seasons": 1,
        "overview": "A fixture series made from the fixture novel Pride and Prejudice.",
        "poster_path": "/pride-series.png",
        "backdrop_path": None,
        "genres": ["Drama"],
        "wikidata_id": "Q900301",
        "imdb_id": "tt9000301",
    },
}
SERIES[series.SHOW_ID] = series.RECORD  # a fictional series with seasons, episodes and services (_test_tmdb_series)
MATCHING = {"movie": MOVIES, "tv": SERIES}

# Every request this fake answered, as its path ("/3/movie/900101"), oldest first.
REQUESTS: list[str] = []


def _json(body: dict | list, status: int = 200) -> httpx.Response:
    return httpx.Response(status, json=body)


def _not_found() -> httpx.Response:
    return _json(
        {"success": False, "status_code": 34, "status_message": "The resource you requested could not be found."}, 404
    )


def _details(kind: str, record: dict, tmdb_id: int) -> dict:
    external = {"imdb_id": record["imdb_id"], "wikidata_id": record["wikidata_id"], "tvdb_id": None}
    body = {
        "id": tmdb_id,
        "overview": record["overview"],
        "tagline": "",
        "poster_path": record["poster_path"],
        "backdrop_path": record["backdrop_path"],
        "genres": [{"id": i + 1, "name": name} for i, name in enumerate(record["genres"])],
        "status": "Ended" if kind == "tv" else "Released",
        "vote_average": 7.5,
        "vote_count": 120,
        "external_ids": external,
        "credits": {"cast": record.get("cast", []), "crew": record.get("crew", [])},
    }
    if kind == "tv":
        body.update(
            name=record["title"],
            original_name=record["original_title"],
            first_air_date=record["first_air_date"],
            episode_run_time=record["episode_run_time"],
            number_of_episodes=record["number_of_episodes"],
            number_of_seasons=record["number_of_seasons"],
            **record.get("details", {}),
        )
    else:
        body.update(
            title=record["title"],
            original_title=record["original_title"],
            release_date=record["release_date"],
            runtime=record["runtime"],
        )
    return body


def _listing(kind: str, record: dict, tmdb_id: int) -> dict:
    date_key = "first_air_date" if kind == "tv" else "release_date"
    title_key = "name" if kind == "tv" else "title"
    return {
        "id": tmdb_id,
        title_key: record["title"],
        date_key: record[date_key],
        "poster_path": record["poster_path"],
        "overview": record["overview"],
        "vote_average": 7.5,
        "vote_count": 120,
    }


def _search(kind: str, params: dict) -> httpx.Response:
    query = str(params.get("query", "")).lower()
    found = [(tmdb_id, rec) for tmdb_id, rec in MATCHING[kind].items() if query and query in rec["title"].lower()]
    results = [_listing(kind, rec, tmdb_id) for tmdb_id, rec in found]
    return _json({"page": 1, "total_pages": 1, "total_results": len(results), "results": results})


def _record(kind: str, tmdb_id_text: str) -> tuple[dict, int] | None:
    if not tmdb_id_text.isdigit() or int(tmdb_id_text) not in MATCHING[kind]:
        return None
    return MATCHING[kind][int(tmdb_id_text)], int(tmdb_id_text)


def _kind_route(kind: str, rest: str) -> httpx.Response:
    if rest == "":
        return _not_found()
    head, _, tail = rest.partition("/")
    found = _record(kind, head)
    if found is None:
        return _not_found()
    record, tmdb_id = found
    if tail in ("", "external_ids"):
        body = _details(kind, record, tmdb_id)
        return _json(body if tail == "" else body["external_ids"])
    own_path = _own_path(tail, record, tmdb_id)
    if own_path is not None:
        return own_path
    found_season = series.season_route(tail) if kind == "tv" else None
    return found_season or _not_found()


def _own_path(tail: str, record: dict, tmdb_id: int) -> httpx.Response | None:
    """The answer of a sub-path TMDB serves on its own (images, providers, credits), or None for any other path."""
    if tail == "images":
        return _json({"id": tmdb_id, **record.get("images", {"posters": [], "backdrops": [], "logos": []})})
    if tail == "watch/providers":
        return _json({"id": tmdb_id, "results": {}})
    if tail == "credits":
        # TMDB answers the credits path on its own; a title page asks for it alongside the details, so it must not
        # depend on the details having been asked first.
        return _json({"id": tmdb_id, "cast": record.get("cast", []), "crew": record.get("crew", [])})
    return None


def _list_route(rest: str) -> httpx.Response:
    """Trending and popular lists: the fixed screens of the kind that are listed, as TMDB's list answers."""
    kind = "tv" if "tv" in rest.split("/") else "movie"
    listed = {tmdb_id: rec for tmdb_id, rec in MATCHING[kind].items() if rec.get("listed", True)}
    results = [_listing(kind, rec, tmdb_id) for tmdb_id, rec in listed.items()]
    return _json({"page": 1, "total_pages": 1, "total_results": len(results), "results": results})


def _api(request: httpx.Request) -> httpx.Response:
    path = request.url.path.removeprefix("/3/")
    REQUESTS.append(request.url.path)
    kind, _, rest = path.partition("/")
    if kind == "trending" or path.endswith("/popular"):
        return _list_route(path)
    if path in ("watch/providers/movie", "watch/providers/tv"):
        return _json(series.providers_body())
    if kind == "search" and rest in MATCHING:
        return _search(rest, dict(request.url.params))
    if kind in MATCHING:
        return _kind_route(kind, rest)
    return _not_found()


def _image(request: httpx.Request) -> httpx.Response:
    # /t/p/{size}/{path}: a fixed PNG per path, so two posters look different
    path = request.url.path
    _size, _, rel = path.removeprefix("/t/p/").partition("/")
    records = (*MOVIES.values(), *SERIES.values())
    known = {r[key] for r in records for key in ("poster_path", "backdrop_path") if r[key]}
    known |= {pic["file_path"] for r in records for group in r.get("images", {}).values() for pic in group}
    known |= series.pictures()
    if f"/{rel}" not in known:
        return httpx.Response(404, text="Not found")
    colour = series.LOGO_COLOURS.get(f"/{rel}")
    return httpx.Response(200, content=png_bytes(sum(map(ord, path)), colour), headers={"content-type": "image/png"})


def handle(request: httpx.Request) -> httpx.Response:
    """Answers one request to TMDB's API or image host; anything else is a 404."""
    if request.url.host == "image.tmdb.org":
        return _image(request)
    if request.url.host == "api.themoviedb.org":
        return _api(request)
    return httpx.Response(404, text="Not found")


def install() -> None:
    """Send TMDB API and image requests of this process to the fixed answers above."""
    tmdb_http.http_client = httpx.Client(transport=httpx.MockTransport(handle))
    tmdb_http.image_http_client = httpx.Client(transport=httpx.MockTransport(handle))


def register_routes(app: FastAPI) -> None:
    """The fake's own test endpoints on the test server: the TMDB paths answered so far, and a clear."""

    @app.get("/_itest/tmdb_requests", include_in_schema=False)
    def _requests() -> dict:
        return {"paths": list(REQUESTS)}

    @app.post("/_itest/tmdb_requests/clear", include_in_schema=False)
    def _clear() -> dict:
        REQUESTS.clear()
        return {"ok": True}
