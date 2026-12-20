#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.141669
Revised: 2026/12/20 21:49:11.383221

The catalog's response shapes (item 85): films, series and books under one
``/catalog`` router. Every id here is a Renar title id (or a Renar person,
edition or artwork id); no answer names the supplier a title came from, and
every picture is a URL on this backend under ``/images/``.
"""

import enum
from typing import Literal

from pydantic import BaseModel

from ..models import AdaptationMatch
from .media import EditionOut


class CatalogType(enum.StrEnum):
    """The kind of a catalog title: a film, a series or a book."""

    film = "film"
    series = "series"
    book = "book"


class BookAuthorOut(BaseModel):
    """One author of a book, in the catalog's order."""

    name: str


class CatalogResultOut(BaseModel):
    """One search, trending or popular result: the fields POST /media takes
    for the title. ``poster_url`` is this backend's image URL for it."""

    id: int  # the Renar title id (item 84), the one a client keeps
    type: CatalogType
    title: str
    year: int | None = None
    poster_url: str | None = None
    overview: str | None = None
    authors: list[BookAuthorOut] = []  # books only
    page_count: int | None = None  # books only
    vote_average: int | None = None  # films and series: the catalog's own grade, 1-100
    vote_count: int = 0


class CatalogSeasonSummaryOut(BaseModel):
    """One season header inside CatalogDetailsOut.seasons (no specials)."""

    season: int
    name: str
    episode_count: int = 0
    air_date: str | None = None


class CatalogDetailsOut(CatalogResultOut):
    """A title's full detail page: GET /catalog/{id}. Film and series fields
    are None for a book, and book fields None for a film or series."""

    original_title: str | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    total_seasons: int | None = None
    genres: list[str] = []
    backdrop_url: str | None = None
    tagline: str | None = None
    show_status: str | None = None
    last_air_year: int | None = None
    # None for films and books (no season structure)
    seasons: list[CatalogSeasonSummaryOut] | None = None
    # the raw "YYYY-MM-DD" release or first-air date, for the "not yet released" badge
    release_date: str | None = None


class ArtworkOut(BaseModel):
    """One alternate poster, backdrop or episode still (GET /catalog/{id}/artwork
    and .../stills). ``artwork_id`` is what a custom poster or backdrop takes;
    ``preview_url`` keeps the picker grid light and ``url`` is the picked size."""

    artwork_id: str
    preview_url: str
    url: str


class CatalogPersonOut(BaseModel):
    """A person in a credit: ``id`` is the Renar person id (people.id)."""

    id: int
    name: str
    profile_url: str | None = None


class CatalogCastOut(CatalogPersonOut):
    character: str = ""


class CatalogCrewOut(CatalogPersonOut):
    """One crew member; ``character`` holds the job title, the director or creator excluded."""

    character: str = ""
    department: str = ""


class CatalogCreditsOut(BaseModel):
    """GET /catalog/{id}/credits: the cast, the crew and the director or creators."""

    cast: list[CatalogCastOut] = []
    crew: list[CatalogCrewOut] = []
    directors: list[CatalogPersonOut] = []
    director_role: str = ""


class CatalogGuestStarOut(CatalogCastOut):
    """A guest star on one episode."""


class CatalogEpisodeOut(BaseModel):
    """One episode in a season listing: GET /catalog/{id}/seasons/{n}."""

    season: int
    episode: int
    name: str
    air_date: str | None = None
    runtime: int | None = None
    overview: str = ""
    still_url: str | None = None
    vote_average: int | None = None
    vote_count: int = 0
    guest_stars: list[CatalogGuestStarOut] = []


class CatalogAdaptationOut(BaseModel):
    """One title at the other end of a book <-> screen link (item 75): the
    films and series a book is adapted into, or the books a film or series is
    based on. ``match`` is said from the book's side: ``direct`` (based on this
    very book), ``part`` (on a part of it) or ``whole`` (on the whole it is part
    of). ``in_library`` is the caller's own."""

    id: int
    type: CatalogType
    title: str
    year: int | None = None
    poster_url: str | None = None
    match: AdaptationMatch
    in_library: bool


class IsbnLookupOut(BaseModel):
    """GET /catalog/isbn/{isbn}: the book an ISBN names (ready for POST /media,
    with ``edition_id`` to keep this edition) and the edition itself."""

    title: CatalogDetailsOut
    edition: EditionOut


ArtworkKind = Literal["poster", "backdrop"]
