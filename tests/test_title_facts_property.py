#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:47:07.613627
Revised: 2026/12/01 10:47:07.613627

Item 64, property: any JSON in the countries, language, companies and networks keys is
accepted without an error, and what is stored is always well formed."""

import random
import string

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import Company, MediaType, Network, Title
from renar_backend.tmdb import tmdb_store

pytestmark = pytest.mark.regression

KEYS = ["original_language", "production_countries", "origin_country", "production_companies", "networks"]


def _scalar(rng: random.Random):
    return rng.choice([
        None,
        True,
        False,
        rng.randint(-5, 2_000_000_000),
        rng.random() * 10,
        "".join(rng.choice(string.printable) for _ in range(rng.randint(0, 12))),
        "US",
        "fr",
        "XYZW",
    ])


def _value(rng: random.Random, depth: int = 0):
    if depth > 2 or rng.random() < 0.4:
        return _scalar(rng)
    if rng.random() < 0.5:
        return [_value(rng, depth + 1) for _ in range(rng.randint(0, 4))]
    return {
        rng.choice(["id", "name", "iso_3166_1", "logo_path", "x"]): _value(rng, depth + 1)
        for _ in range(rng.randint(0, 4))
    }


@pytest.mark.parametrize("seed", range(25))
def test_any_json_under_the_fact_keys_is_accepted_and_stored_well_formed(client, seed):
    rng = random.Random(seed)
    db = SessionLocal()
    try:
        title = Title(media_type=rng.choice([MediaType.film, MediaType.tv_show]), title=f"Prop {seed}", title_key=None)
        title.tmdb_id = None
        db.add(title)
        db.flush()
        for _ in range(3):
            payload = {key: _value(rng) for key in KEYS if rng.random() < 0.8}
            tmdb_store.sync_title_details(db, title, payload)
            db.flush()
        assert title.original_language is None or len(title.original_language) <= 10
        for company in db.query(Company).all():
            assert isinstance(company.tmdb_id, int) and company.name
        for network in db.query(Network).all():
            assert isinstance(network.tmdb_id, int) and network.name
    finally:
        db.rollback()
        db.close()
