#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:11:19.628427
Revised: 2026/12/15 01:11:19.628427

A TMDB 404 clears a title's tmdb id only while it is still the id that was
fetched. A relink that lands during the scan keeps the new match.
"""

from _catalog_helpers import seed_title
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title
from renar_backend.social import notifier

OLD_TMDB_ID = 880201
NEW_TMDB_ID = 880202


def _seed_title(tmdb_id: int) -> int:
    with SessionLocal() as db:
        return seed_title(db, MediaType.tv_show, tmdb_id=tmdb_id, title="Scanned")


def test_a_404_for_the_old_id_keeps_a_relink_made_during_the_scan():
    title_id = _seed_title(OLD_TMDB_ID)

    def _relink_then_404(tmdb_id: int) -> dict:
        with SessionLocal() as other:
            other.get(Title, title_id).tmdb_id = NEW_TMDB_ID
            other.commit()
        raise HTTPException(status_code=404, detail="gone")

    with SessionLocal() as db:
        assert notifier._refresh_title(db, title_id, OLD_TMDB_ID, fetch=_relink_then_404) is None
    with SessionLocal() as db:
        assert db.get(Title, title_id).tmdb_id == NEW_TMDB_ID


def test_a_404_for_the_current_id_clears_it_for_rematching():
    title_id = _seed_title(OLD_TMDB_ID)

    def _404(tmdb_id: int) -> dict:
        raise HTTPException(status_code=404, detail="gone")

    with SessionLocal() as db:
        assert notifier._refresh_title(db, title_id, OLD_TMDB_ID, fetch=_404) is None
    with SessionLocal() as db:
        assert db.get(Title, title_id).tmdb_id is None
