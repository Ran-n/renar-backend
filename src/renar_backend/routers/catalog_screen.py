#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.124412
Revised: 2026/12/15 10:31:36.946593

The screen side of the catalog (item 85): a film's or series' credits, a
series' seasons and episodes, and the alternate posters, backdrops and stills
a custom picture is picked from. Every person is named by Renar id
(people.id) and every picture by a /images/ URL or an artwork id.
"""

from typing import Literal

from fastapi import APIRouter, Depends, HTTPException, Path, Query, status
from sqlalchemy.orm import Session

from ..catalog.title_ids import catalog_key, resolve_title
from ..database import get_db
from ..image_urls import STILL_SIZE, artwork_id_for, artwork_image_url, person_image_url, still_image_url
from ..models import MediaType, Title, User
from ..schemas import PG_INT32_MAX, SEASON_MIN
from ..schemas.catalog import (
    ArtworkOut,
    CatalogCastOut,
    CatalogCreditsOut,
    CatalogCrewOut,
    CatalogEpisodeOut,
    CatalogGuestStarOut,
    CatalogPersonOut,
)
from ..tmdb.title_people import people_ids
from ..tmdb.tmdb_http import TMDB_KIND, tmdb_get
from ..tmdb.tmdb_store import TmdbFetch, cached_tmdb
from ..users.auth import get_current_user
from ._catalog_map import cast_of, credit_person, crew_of, directors_of, malformed_is_unavailable, map_episode
from .catalog import LANGUAGE, TITLE_ID

router = APIRouter(prefix="/catalog", tags=["catalog"])

_ARTWORK_KINDS = {"poster": ("posters", "w185", "w500"), "backdrop": ("backdrops", "w300", "w780")}
_EPISODE_MIN = 1
_ARTWORK_LIMIT = 40


def _screen_title(db: Session, title_id: int, what: str) -> tuple[Title, int]:
    """The title a screen route names and its catalog key. Only a film or a
    series has ``what``: a book is 422 for it."""
    title = resolve_title(db, title_id)
    if title.media_type == MediaType.book:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=f"A book has no {what}")
    return title, catalog_key(title)


def _people_by_id(db: Session, raw: list[dict]) -> dict[int, int]:
    """Credit entries' TMDB person id -> Renar person id, the rows made or renamed."""
    return people_ids(db, raw)


def _person_out(cls, ids: dict[int, int], raw: dict, **extra):
    """One credit's person as an answer, None when the entry has no usable id."""
    person_id = ids.get(raw.get("id"))
    if person_id is None:
        return None
    photo = person_image_url(person_id) if raw.get("profile_path") else None
    return cls(id=person_id, name=raw["name"], profile_url=photo, **extra)


def _answers(cls, ids: dict[int, int], raws: list[dict], **fields) -> list:
    return [out for raw in raws if (out := _person_out(cls, ids, raw, **_pick(raw, fields))) is not None]


def _pick(raw: dict, fields: dict) -> dict:
    """The per-entry fields a credit line takes from its raw entry."""
    return {name: raw.get(source, "") or "" for name, source in fields.items()}


def _directors(db: Session, title: Title, *, key: int, data: dict) -> tuple[list[dict], str]:
    """The film's director, or the series' creators, and the role line naming them."""
    if title.media_type == MediaType.film:
        return directors_of(data), "Directed by"
    details = cached_tmdb(db, title.media_type, key, fetch=TmdbFetch("details", f"/tv/{key}"))
    return [credit_person(p) for p in details.get("created_by", [])], "Created by"


@router.get("/{title_id}/credits", response_model=CatalogCreditsOut)
def catalog_credits(
    title_id: int = TITLE_ID,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The cast, the crew and the director (or creators) of a film or series."""
    title, key = _screen_title(db, title_id, "credits")
    data = cached_tmdb(
        db, title.media_type, key, fetch=TmdbFetch("credits", f"/{TMDB_KIND[title.media_type.value]}/{key}/credits")
    )
    with malformed_is_unavailable("credits"):
        directors, role = _directors(db, title, key=key, data=data)
        cast, crew = cast_of(data), crew_of(data)
        ids = _people_by_id(db, cast + crew + directors)
        answer = CatalogCreditsOut(
            cast=_answers(CatalogCastOut, ids, cast, character="character"),
            crew=_answers(CatalogCrewOut, ids, crew, character="character", department="department"),
            directors=_answers(CatalogPersonOut, ids, directors),
            director_role=role,
        )
    db.commit()
    return answer


@router.get("/{title_id}/seasons/{season}", response_model=list[CatalogEpisodeOut])
def catalog_season(
    title_id: int = TITLE_ID,
    season: int = Path(ge=SEASON_MIN, le=PG_INT32_MAX),
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The episodes of one season of a series, guest stars included."""
    title, key = _screen_title(db, title_id, "seasons")
    if title.media_type != MediaType.tv_show:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Only a series has seasons")
    fetch = TmdbFetch("season", f"/tv/{key}/season/{season}", season=season, language=language)
    data = cached_tmdb(db, MediaType.tv_show, key, fetch=fetch)
    with malformed_is_unavailable("season"):
        mapped = [map_episode(season, e) for e in data.get("episodes", [])]
        guests = [g for episode in mapped for g in episode["guest_stars"]]
        ids = _people_by_id(db, guests)
        # each answer is checked against its model here: a field of the wrong type is the 502, not a 500 on the way out
        answers = [CatalogEpisodeOut.model_validate(_episode_answer(title.id, episode, ids)) for episode in mapped]
    db.commit()
    return answers


def _episode_answer(title_id: int, episode: dict, ids: dict[int, int]) -> dict:
    still = episode["still"]
    return {
        "season": episode["season"],
        "episode": episode["episode"],
        "name": episode["name"],
        "air_date": episode["air_date"],
        "runtime": episode["runtime"],
        "overview": episode["overview"],
        "still_url": _still_url(title_id, episode, still),
        "vote_average": episode["vote_average"],
        "vote_count": episode["vote_count"],
        "guest_stars": _answers(CatalogGuestStarOut, ids, episode["guest_stars"], character="character"),
    }


def _still_url(title_id: int, episode: dict, still: str | None) -> str | None:
    return still_image_url(title_id, episode["season"], episode["episode"]) if still else None


@router.get("/{title_id}/artwork", response_model=list[ArtworkOut])
def catalog_artwork(
    title_id: int = TITLE_ID,
    kind: Literal["poster", "backdrop"] = Query(default="poster"),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The catalog's alternate posters or backdrops of a film or series: the
    curated list a custom picture is picked from (``artwork_id`` takes it)."""
    title, key = _screen_title(db, title_id, "artwork")
    listing, preview, full = _ARTWORK_KINDS[kind]
    data = tmdb_get(f"/{TMDB_KIND[title.media_type.value]}/{key}/images", {"include_image_language": "en,null"})
    with malformed_is_unavailable("artwork"):
        return _artwork_answers(data.get(listing, [])[:_ARTWORK_LIMIT], preview, full)


def _artwork_answers(pictures: list[dict], preview: str, full: str) -> list[dict]:
    answers = []
    for picture in pictures:
        path = picture.get("file_path")
        artwork_id = artwork_id_for(path) if path else None
        if artwork_id is not None:
            answers.append({
                "artwork_id": artwork_id,
                "preview_url": artwork_image_url(artwork_id, preview),
                "url": artwork_image_url(artwork_id, full),
            })
    return answers


@router.get("/{title_id}/seasons/{season}/episodes/{episode}/stills", response_model=list[ArtworkOut])
def catalog_episode_stills(
    title_id: int = TITLE_ID,
    season: int = Path(ge=SEASON_MIN, le=PG_INT32_MAX),
    episode: int = Path(ge=_EPISODE_MIN, le=PG_INT32_MAX),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The catalog's alternate stills of one episode: the list a custom still is picked from."""
    title, key = _screen_title(db, title_id, "stills")
    if title.media_type != MediaType.tv_show:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Only a series has stills")
    data = tmdb_get(
        f"/tv/{key}/season/{season}/episode/{episode}/images",
        {"include_image_language": "en,null"},
    )
    with malformed_is_unavailable("stills"):
        return _artwork_answers(data.get("stills", [])[:_ARTWORK_LIMIT], STILL_SIZE, "original")
