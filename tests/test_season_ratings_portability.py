#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:03.452239
Revised: 2026/12/24 20:21:42.020508

Season ratings across deletes, export and import.
"""

import io
import json
import time

import py7zr
import pytest
from _catalog_helpers import catalog_title_id
from _season_helpers import _EpisodeRef, _episodes, _rate, _SeasonRef, _show, _watch, make_show
from _waits import PATIENCE_S

from renar_backend.database import SessionLocal
from renar_backend.models import SeasonRating
from renar_backend.users import export_format

pytestmark = pytest.mark.regression


@pytest.fixture
def show(client, alice):
    return make_show(client, alice)


# ---------- lifecycle ----------


def test_deleting_the_show_removes_its_season_ratings(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert client.delete(f"/media/{item['id']}", headers=headers).status_code == 204
    db = SessionLocal()
    try:
        assert db.query(SeasonRating).count() == 0
    finally:
        db.close()


def test_deleting_the_account_removes_its_season_ratings(client, show, alice):
    from conftest import hard_delete

    item, headers = show
    user, _ = alice
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    hard_delete(user["id"])
    db = SessionLocal()
    try:
        assert db.query(SeasonRating).count() == 0
    finally:
        db.close()


# ---------- export / import ----------


def _wait(client, headers, url: str, *, done) -> dict:
    deadline = time.monotonic() + PATIENCE_S
    while time.monotonic() < deadline:
        body = client.get(url, headers=headers).json()
        if done(body):
            return body
        time.sleep(0.05)
    raise AssertionError(f"{url} never finished")


def _import(client, headers, rows: list[dict]) -> dict:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        zf.writestr("{}", "profile.json")
        zf.writestr(json.dumps(rows), "library.json")
    r = client.post("/import", files={"file": ("x.7z", buf.getvalue(), "application/x-7z-compressed")}, headers=headers)
    assert r.status_code == 202, r.text
    body = _wait(client, headers, "/import/status", done=lambda b: b["finished"])
    assert body["error"] is None, body
    return body


def test_export_carries_season_ratings(client, show, tmp_path):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert client.post("/export/data", headers=headers).status_code == 202
    _wait(client, headers, "/export/data/status", done=lambda b: b["state"] in ("ready", "failed"))
    r = client.get("/export/data/download", headers=headers)
    assert r.status_code == 200, r.text
    with py7zr.SevenZipFile(io.BytesIO(r.content), "r") as zf:
        zf.extractall(path=tmp_path)
    library = json.loads((tmp_path / "library.json").read_text())
    assert library[0]["season_ratings"] == [{"season": 1, "rating": 88}]


def test_import_restores_season_ratings_and_skips_bad_rows(client, alice):
    """Valid season grades come back; an existing grade is never
    overwritten; malformed rows (bad season, bad rating, not an object, a
    repeated season) are skipped without failing the import."""
    _, headers = alice
    item = _show(client, headers, title_id=catalog_title_id("tv_show", 9_000_901, "Probe"), title="Probe")
    db = SessionLocal()
    try:
        db.add(SeasonRating(media_item_id=item["id"], season=1, rating=40))
        db.commit()
    finally:
        db.close()
    _import(
        client,
        headers,
        [
            {
                "source": "series",
                "title": "Probe",
                "ref": "9000901",
                "status": "watching",
                "season_ratings": [
                    {"season": 1, "rating": 99},  # already rated: kept at 40
                    {"season": 2, "rating": 75},
                    {"season": 2, "rating": 10},  # repeated season: first wins
                    {"season": 3, "rating": 0},
                    {"season": 4, "rating": "9"},
                    {"season": -1, "rating": 50},
                    {"season": "5", "rating": 50},
                    {"season": True, "rating": 50},
                    {"rating": 50},
                    "junk",
                ],
            }
        ],
    )
    assert _episodes(client, headers, item["id"])["season_ratings"] == [
        {"season": 1, "rating": 40},
        {"season": 2, "rating": 75},
    ]


def test_import_without_season_ratings_key_is_fine(client, alice):
    """Exports made before season ratings existed have no such key."""
    _, headers = alice
    _import(client, headers, [{"source": "series", "title": "Old", "ref": "9000902", "status": "watching"}])
    assert [item["title"] for item in client.get("/media", headers=headers).json()] == ["Old"]
    db = SessionLocal()
    try:
        assert db.query(SeasonRating).count() == 0
    finally:
        db.close()
