#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:47:44.923805
Revised: 2026/12/07 15:39:18.389968

Item 65, property: any JSON in the credits and created_by is accepted without an error, the
cast is capped, and every stored person row is well formed."""

import random
import string

import pytest
from sqlalchemy import text

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title
from renar_backend.tmdb.title_people import CAST_LIMIT, sync_title_people

pytestmark = pytest.mark.regression


def _scalar(rng: random.Random):
    return rng.choice([
        None,
        True,
        -3,
        rng.randint(0, 99999),
        rng.random(),
        "".join(rng.choice(string.printable) for _ in range(rng.randint(0, 10))),
        "Director",
    ])


def _member(rng: random.Random) -> dict | object:
    if rng.random() < 0.15:
        return _scalar(rng)
    return {
        "id": rng.choice([rng.randint(1, 30), _scalar(rng)]),
        "name": rng.choice(["Ana", "", "   ", _scalar(rng), "x" * rng.randint(0, 260)]),
        "character": rng.choice([None, "Hero", _scalar(rng)]),
        "profile_path": rng.choice([None, "/p.jpg", _scalar(rng)]),
        "job": rng.choice(["Director", "Editor", _scalar(rng)]),
    }


def _people(rng: random.Random, limit: int):
    if rng.random() < 0.1:
        return _scalar(rng)
    return [_member(rng) for _ in range(rng.randint(0, limit))]


@pytest.mark.parametrize("seed", range(25))
def test_any_credits_are_accepted_capped_and_stored_well_formed(client, seed):
    rng = random.Random(seed)
    db = SessionLocal()
    try:
        media = rng.choice([MediaType.film, MediaType.tv_show])

        title = Title(media_type=media, title=f"People {seed}", title_key=None)
        db.add(title)
        db.flush()
        for _ in range(3):
            credits = {"cast": _people(rng, 30), "crew": _people(rng, 30)}
            details = {"created_by": _people(rng, 3)}
            sync_title_people(db, title, details, credits=credits)
            db.flush()
        rows = db.execute(
            text(
                "SELECT tp.role::text, tp.position, p.tmdb_id, p.name FROM title_people tp "
                "JOIN people p ON p.id = tp.person_id WHERE tp.title_id = :t"
            ),
            {"t": title.id},
        ).all()
        assert len([r for r in rows if r[0] == "cast"]) <= CAST_LIMIT
        for role, position, tmdb_id, name in rows:
            assert role in {"cast", "director", "creator"}
            assert position >= 0 and tmdb_id > 0 and name
    finally:
        db.rollback()
        db.close()
