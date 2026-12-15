#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:06:01.471236
Revised: 2026/12/13 21:35:34.594443

Item 65: a title's main cast, directors and creators, stored as rows.

Read from the TMDB details payload and its credits, both already fetched by
the details sync (DETAILS_EXTRAS). Per role, a non-empty list replaces the
title's stored people of that role; an empty or missing list leaves them. A
person is upserted by TMDB id, so a renamed one follows TMDB. Only the first
CAST_LIMIT cast members are stored, in TMDB's order; the full crew stays in
the credits cache, which the title page reads.
"""

import logging
from typing import NamedTuple

from sqlalchemy import delete
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..models import MediaType, Person, PersonRole, Title, TitlePerson, utcnow

_log = logging.getLogger(__name__)

CAST_LIMIT = 20
NAME_MAX = 200
PROFILE_PATH_MAX = 300
CHARACTER_MAX = 300
DIRECTOR_JOB = "Director"


class _Member(NamedTuple):
    tmdb_id: int
    name: str
    profile_path: str | None
    character: str | None


def _is_tmdb_id(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value > 0


def _text(value: object, limit: int) -> str | None:
    if isinstance(value, str) and value.strip():
        return value.strip()[:limit]
    return None


def _members(raw: object, label: str, *, limit: int | None = None, job: str | None = None) -> list[_Member]:
    """The well-formed members of one role, in order, first per person, up to `limit`
    of them. Others are skipped and logged at DEBUG."""
    if not isinstance(raw, list):
        return []
    found: dict[int, _Member] = {}
    for item in raw:
        if limit is not None and len(found) >= limit:
            break
        if job is not None and not (isinstance(item, dict) and item.get("job") == job):
            continue
        if not (isinstance(item, dict) and _is_tmdb_id(item.get("id"))):
            _log.debug("skipping malformed %s entry: %.120r", label, item)
            continue
        name = _text(item.get("name"), NAME_MAX)
        if name is None:
            _log.debug("skipping %s entry without a name: %.120r", label, item)
            continue
        member = _Member(
            item["id"],
            name,
            _text(item.get("profile_path"), PROFILE_PATH_MAX),
            _text(item.get("character"), CHARACTER_MAX),
        )
        found.setdefault(item["id"], member)
    return list(found.values())


def _upsert_people(db: Session, members: list[_Member]) -> dict[int, int]:
    """TMDB id -> people.id, creating or renaming the rows and marking them
    seen now (catalog/title_gc.py keeps a person seen in the last 30 days)."""
    now = utcnow()
    rows = [
        {"tmdb_id": m.tmdb_id, "name": m.name, "profile_path": m.profile_path, "last_seen_at": now} for m in members
    ]
    upsert = pg_insert(Person).values(rows)
    upsert = upsert.on_conflict_do_update(
        index_elements=["tmdb_id"],
        set_={
            "name": upsert.excluded.name,
            "profile_path": upsert.excluded.profile_path,
            "last_seen_at": upsert.excluded.last_seen_at,
        },
    ).returning(Person.id, Person.tmdb_id)
    return {tmdb_id: person_id for person_id, tmdb_id in db.execute(upsert).all()}


def people_ids(db: Session, raw: list[dict]) -> dict[int, int]:
    """TMDB credit entries (``id``, ``name``, ``profile_path``) -> people.id,
    upserted like a title's cast (item 85: credits name people by Renar id).
    Malformed entries are skipped; the caller commits."""
    members = _members(raw, "credit")
    return _upsert_people(db, members) if members else {}


def _replace_role(db: Session, title_id: int, role: PersonRole, *, members: list[_Member]) -> None:
    if not members:
        return
    ids = _upsert_people(db, members)
    db.execute(delete(TitlePerson).where(TitlePerson.title_id == title_id, TitlePerson.role == role))
    rows = [
        {
            "title_id": title_id,
            "person_id": ids[member.tmdb_id],
            "role": role,
            "position": position,
            "character": member.character,
        }
        for position, member in enumerate(members)
    ]
    db.execute(pg_insert(TitlePerson).values(rows).on_conflict_do_nothing())


def sync_title_people(db: Session, title: Title, details: dict, *, credits: dict | None) -> None:
    """Store the cast (from credits), a film's directors (from credits) and a show's
    creators (from the details). A missing credits payload leaves the cast and directors."""
    if title.media_type not in (MediaType.film, MediaType.tv_show):  # a book has no TMDB people (item 74)
        raise ValueError(f"no TMDB people for media type {title.media_type!r}")
    if title.id is None:
        db.flush()
    if isinstance(credits, dict):
        _replace_role(db, title.id, PersonRole.cast, members=_members(credits.get("cast"), "cast", limit=CAST_LIMIT))
        if title.media_type == MediaType.film:
            directors = _members(credits.get("crew"), "crew", job=DIRECTOR_JOB)
            _replace_role(db, title.id, PersonRole.director, members=directors)
    if title.media_type == MediaType.tv_show:
        creators = _members(details.get("created_by"), "creator")
        _replace_role(db, title.id, PersonRole.creator, members=creators)
