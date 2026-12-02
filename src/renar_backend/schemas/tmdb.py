#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:54.159101
Revised: 2026/11/30 00:50:20.916748

TMDB lookup and details response schemas.
"""

from pydantic import BaseModel

# ---------- tmdb ----------


class TmdbResultOut(BaseModel):
    """One search/trending/popular result — shape returned by /tmdb/search,
    /tmdb/trending, and /tmdb/popular. Mirrors _map_results() and
    _map_local_titles() (the TMDB-down fallback) in routers/tmdb.py."""

    tmdb_id: int
    title: str
    year: int | None = None
    poster_url: str | None = None
    overview: str = ""
    # None in the local-catalog fallback (_map_local_titles) when TMDB is down;
    # always an int from the live TMDB path (_map_results, which sets 0 for no data)
    vote_average: int | None = None
    vote_count: int = 0


class TmdbSeasonSummaryOut(BaseModel):
    """Season header inside TmdbDetailsOut.seasons — one entry per non-special
    season. Mirrors the inner dict in _map_details()."""

    season: int
    name: str
    episode_count: int = 0
    air_date: str | None = None


class TmdbDetailsOut(BaseModel):
    """Full title detail page — shape returned by GET /tmdb/details.
    Mirrors _map_details() in routers/tmdb.py field-for-field."""

    tmdb_id: int
    title: str | None = None
    original_title: str | None = None
    year: int | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    total_seasons: int | None = None
    genres: list[str] = []
    poster_url: str | None = None
    backdrop_url: str | None = None
    overview: str | None = None
    tagline: str | None = None
    vote_average: int | None = None
    vote_count: int = 0
    show_status: str | None = None
    last_air_year: int | None = None
    # None for films (they have no season structure)
    seasons: list[TmdbSeasonSummaryOut] | None = None
    # Raw TMDB "YYYY-MM-DD" release/first-air date; distinct from `year` —
    # used by the frontend to badge a not-yet-released title.
    release_date: str | None = None


class TmdbImageOut(BaseModel):
    """One alternate poster/backdrop/episode-still entry — shape returned by
    /tmdb/posters, /tmdb/backdrops, and /tmdb/episode-stills."""

    preview_url: str
    url: str


class TmdbPersonOut(BaseModel):
    """Director / creator entry inside TmdbCreditsOut.directors."""

    name: str
    profile_url: str | None = None


class TmdbCastMemberOut(BaseModel):
    """One cast member in TmdbCreditsOut.cast."""

    name: str
    character: str = ""
    profile_url: str | None = None


class TmdbCrewMemberOut(BaseModel):
    """One crew member in TmdbCreditsOut.crew (excludes the director/creator,
    who surfaces in TmdbCreditsOut.directors instead)."""

    name: str
    # job title (e.g. "Screenplay", "Director of Photography")
    character: str = ""
    department: str = ""
    profile_url: str | None = None


class TmdbGuestStarOut(BaseModel):
    """Guest star on one episode, nested inside TmdbEpisodeOut.guest_stars."""

    name: str
    character: str = ""
    profile_url: str | None = None


class TmdbCreditsOut(BaseModel):
    """Full credits bundle — shape returned by GET /tmdb/credits.
    Mirrors the return dict of credits_tmdb() in routers/tmdb.py."""

    cast: list[TmdbCastMemberOut] = []
    crew: list[TmdbCrewMemberOut] = []
    directors: list[TmdbPersonOut] = []
    director_role: str = ""


class TmdbEpisodeOut(BaseModel):
    """One episode in a season listing — shape returned by GET /tmdb/season.
    Mirrors the inner dict of season_tmdb() in routers/tmdb.py."""

    season: int
    episode: int
    name: str
    air_date: str | None = None
    runtime: int | None = None
    overview: str = ""
    still_url: str | None = None
    vote_average: int | None = None
    vote_count: int = 0
    guest_stars: list[TmdbGuestStarOut] = []
