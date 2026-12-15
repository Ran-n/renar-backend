#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.191382
Revised: 2026/12/10 22:01:36.812899

Test stand-ins for the catalog (item 85). ``fake_tmdb`` answers TMDB's HTTP
API by path from a dict of recorded JSON, the way ``fake_openlibrary`` does
for Open Library; ``seed_title`` makes a catalog title in the database and
returns its Renar id, so a test can name it by ``title_id`` as a client does.
"""

import httpx
import pytest
from sqlalchemy.orm import Session

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title
from renar_backend.routers import _picture_sources
from renar_backend.tmdb import tmdb_http

FILM = {
    "id": 603,
    "title": "The Matrix",
    "release_date": "1999-03-31",
    "runtime": 136,
    "overview": "A hacker learns the truth.",
    "poster_path": "/matrix.jpg",
    "backdrop_path": "/matrix-bg.jpg",
    "genres": [{"name": "Science Fiction"}],
    "vote_average": 8.2,
    "vote_count": 25000,
    "tagline": "Welcome to the real world.",
    "original_title": "The Matrix",
}
SHOW = {
    "id": 1399,
    "name": "Game of Thrones",
    "first_air_date": "2011-04-17",
    "overview": "Nine noble families fight.",
    "poster_path": "/got.jpg",
    "genres": [{"name": "Drama"}],
    "episode_run_time": [60],
    "number_of_episodes": 73,
    "number_of_seasons": 8,
    "status": "Ended",
    "last_air_date": "2019-05-19",
    "seasons": [
        {"season_number": 0, "name": "Specials", "episode_count": 2, "air_date": None},
        {"season_number": 1, "name": "Season 1", "episode_count": 10, "air_date": "2011-04-17"},
    ],
    "created_by": [{"id": 9001, "name": "David Benioff", "profile_path": "/db.jpg"}],
}
SEARCH = {"results": [{"id": 603, "title": "The Matrix", "release_date": "1999-03-31", "poster_path": "/matrix.jpg"}]}
CREDITS = {
    "cast": [
        {"id": 101, "name": "Keanu Reeves", "character": "Neo", "profile_path": "/keanu.jpg"},
        {"id": 102, "name": "No Photo", "character": "Extra", "profile_path": None},
    ],
    "crew": [
        {"id": 201, "name": "Lana Wachowski", "job": "Director", "department": "Directing"},
        {"id": 202, "name": "Editor Person", "job": "Editor", "department": "Editing", "profile_path": "/ed.jpg"},
    ],
}
SEASON = {
    "episodes": [
        {
            "episode_number": 1,
            "name": "Winter Is Coming",
            "air_date": "2011-04-17",
            "runtime": 62,
            "overview": "Starks.",
            "still_path": "/still1.jpg",
            "vote_average": 8.1,
            "vote_count": 100,
            "guest_stars": [{"id": 301, "name": "Guest Star", "character": "Guest", "profile_path": "/gs.jpg"}],
        },
        {"episode_number": 2, "name": "The Kingsroad", "air_date": "2011-04-24", "still_path": None},
    ]
}
IMAGES_POSTERS = {"posters": [{"file_path": "/alt1.jpg"}, {"file_path": None}]}
IMAGES_BACKDROPS = {"backdrops": [{"file_path": "/bg1.jpg"}]}
IMAGES_STILLS = {"stills": [{"file_path": "/st1.jpg"}]}


class FakeFilmCatalog:
    """TMDB's HTTP answers by path (without the ``/3`` prefix), and its picture
    host's bytes by path (``/t/p/...``). Anything not recorded answers 404;
    ``status`` makes every API answer that code; ``down`` refuses connections."""

    def __init__(self) -> None:
        self.json: dict[str, object] = {}
        self.bytes: dict[str, bytes] = {}
        self.calls: list[str] = []
        self.image_calls: list[str] = []
        self.status: int | None = None
        self.down = False

    def handler(self, request: httpx.Request) -> httpx.Response:
        if request.url.host != "api.themoviedb.org":
            return self._picture(request)
        path = request.url.path.removeprefix("/3")
        self.calls.append(path)
        if self.status is not None:
            return httpx.Response(self.status, request=request)
        if path in self.json:
            return httpx.Response(200, json=self.json[path], request=request)
        return httpx.Response(404, request=request)

    def _picture(self, request: httpx.Request) -> httpx.Response:
        if self.down:
            raise httpx.ConnectError("down", request=request)
        self.image_calls.append(request.url.path)
        if request.url.path in self.bytes:
            return httpx.Response(200, content=self.bytes[request.url.path], request=request)
        return httpx.Response(404, request=request)

    def record_film(self, film_id: int = 603, film: dict = FILM) -> None:
        self.json[f"/movie/{film_id}"] = film

    def record_show(self, show_id: int = 1399, show: dict = SHOW) -> None:
        self.json[f"/tv/{show_id}"] = show


@pytest.fixture
def fake_tmdb(monkeypatch) -> FakeFilmCatalog:
    fake = FakeFilmCatalog()
    client = httpx.Client(transport=httpx.MockTransport(fake.handler))
    monkeypatch.setattr(tmdb_http, "http_client", client)
    monkeypatch.setattr(_picture_sources, "image_http_client", client)
    monkeypatch.setattr(settings, "tmdb_api_key", "test-key")
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    return fake


SEED_FIELDS = ("tmdb_id", "openlibrary_work_id", "title", "year", "poster_url")


def seed_title(db: Session, media_type: MediaType, **fields) -> int:
    """A catalog title (one with a catalog id, or a text-named one when neither
    id is given), committed; returns its Renar title id. ``fields`` takes any of
    SEED_FIELDS; ``title`` defaults to "Seeded"."""
    unknown = set(fields) - set(SEED_FIELDS)
    if unknown:
        raise TypeError(f"seed_title takes no {sorted(unknown)}")
    values = {"title": "Seeded", **fields}
    tmdb_id = values.get("tmdb_id")
    work_id = values.get("openlibrary_work_id")
    row = Title(
        media_type=media_type,
        tmdb_id=tmdb_id,
        openlibrary_work_id=work_id,
        title=values["title"],
        year=values.get("year"),
        poster_url=values.get("poster_url"),
        title_key=None if (tmdb_id or work_id) else values["title"].lower(),
    )
    db.add(row)
    db.commit()
    return row.id


def catalog_title_id(media_type: MediaType | str, tmdb_id: int, title: str = "Seeded") -> int:
    """The Renar id of the catalog title with this TMDB id: committed the first
    time, the same id after (what a search or details answer would have
    upserted). Tests send it as ``title_id``."""
    kind = MediaType(media_type)
    with SessionLocal() as db:
        row = db.query(Title).filter_by(media_type=kind, tmdb_id=tmdb_id).first()
        return row.id if row else seed_title(db, kind, tmdb_id=tmdb_id, title=title)
