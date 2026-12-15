#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.387155
Revised: 2026/12/10 19:52:09.176641

Status history through the importers (item 58): a Renar export carries each
entry's status history and an import restores it; a file without the key
gets one dateless row; a status an import sets has no invented moment.
"""

import io
import json
from datetime import UTC, datetime

import py7zr
import pytest
from _catalog_helpers import catalog_title_id
from test_renar_import import _download_export, _register_and_login, _wait_for_ready

from renar_backend.catalog.status_history import date_latest_status
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, WatchStatus
from renar_backend.users import export_format

pytestmark = pytest.mark.regression


def _import(client, headers, rows: list[dict]) -> None:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        zf.writestr("{}", "profile.json")
        zf.writestr(json.dumps(rows), "library.json")
    r = client.post(
        "/import",
        files={"file": ("renar-export.7z", buf.getvalue(), "application/x-7z-compressed")},
        headers=headers,
    )
    assert r.status_code == 202, r.text
    body = _wait_for_ready(client, headers)
    assert body["error"] is None, body


def _history(client, headers, tmdb_id: int) -> list[dict]:
    item = client.get(f"/media/by-title/{catalog_title_id('film', tmdb_id)}", headers=headers).json()
    r = client.get(f"/media/{item['id']}/status-history", headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def test_export_then_import_into_a_fresh_account_gives_the_same_history(client, alice):
    _, headers = alice
    item = client.post(
        "/media", json={"media_type": "film", "title_id": catalog_title_id("film", 901, "Heat")}, headers=headers
    ).json()
    client.patch(f"/media/{item['id']}", json={"status": "watching"}, headers=headers)
    client.patch(f"/media/{item['id']}", json={"status": "dropped"}, headers=headers)
    client.patch(f"/media/{item['id']}", json={"status": "completed"}, headers=headers)
    before = _history(client, headers, 901)
    assert len(before) == 4

    archive = _download_export(client, headers)
    dana = _register_and_login(client, "dana")
    r = client.post(
        "/import",
        files={"file": ("renar-export.7z", archive, "application/x-7z-compressed")},
        headers=dana,
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, dana)["error"] is None
    assert _history(client, dana, 901) == before


def test_a_file_without_the_key_gets_one_dateless_row(client, alice):
    _, headers = alice
    rows = [{"source": "films", "title": "Old", "ref": "902", "status": "watching"}]
    _import(client, headers, rows)
    assert _history(client, headers, 902) == [{"status": "watching", "changed_at": None}]


def test_unknown_statuses_are_skipped_and_unreadable_dates_are_kept_dateless(client, alice):
    _, headers = alice
    history = [
        {"status": "bogus", "changed_at": "2026-01-03T00:00:00+00:00"},
        {"status": "dropped", "changed_at": "not a date"},
        {"status": "watching", "changed_at": "2026-01-02T03:04:05+00:00"},
    ]
    rows = [{"source": "films", "title": "Mixed", "ref": "903", "status": "dropped", "status_history": history}]
    _import(client, headers, rows)
    result = _history(client, headers, 903)
    assert [row["status"] for row in result] == ["dropped", "watching"]
    assert result[0]["changed_at"] is None
    assert datetime.fromisoformat(result[1]["changed_at"]) == datetime(2026, 1, 2, 3, 4, 5, tzinfo=UTC)


def test_naive_dates_in_a_file_are_read_as_utc(client, alice):
    _, headers = alice
    rows = [
        {
            "source": "films",
            "title": "Naive",
            "ref": "904",
            "status": "watching",
            "status_history": [{"status": "watching", "changed_at": "2026-02-02T10:00:00"}],
        }
    ]
    _import(client, headers, rows)
    assert datetime.fromisoformat(_history(client, headers, 904)[0]["changed_at"]) == datetime(
        2026, 2, 2, 10, 0, tzinfo=UTC
    )


def test_a_status_an_import_sets_on_an_existing_entry_has_no_moment(client, alice):
    _, headers = alice
    item = client.post(
        "/media", json={"media_type": "film", "title_id": catalog_title_id("film", 905, "Set")}, headers=headers
    ).json()
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, item["id"])
        entry.status = WatchStatus.completed
        db.flush()
        date_latest_status(db, item["id"], None)
        db.commit()
    result = client.get(f"/media/{item['id']}/status-history", headers=headers).json()
    assert [row["status"] for row in result] == ["completed", "want_to_watch"]
    assert result[0]["changed_at"] is None
    assert result[1]["changed_at"] is not None  # earlier transactions keep their dates


def test_dating_with_a_moment_sets_the_newest_row(client, alice):
    _, headers = alice
    item = client.post(
        "/media", json={"media_type": "film", "title_id": catalog_title_id("film", 906, "Dated")}, headers=headers
    ).json()
    moment = datetime(2025, 5, 5, 12, 0, tzinfo=UTC)
    with SessionLocal() as db:
        date_latest_status(db, item["id"], moment)
        db.commit()
    result = client.get(f"/media/{item['id']}/status-history", headers=headers).json()
    assert datetime.fromisoformat(result[0]["changed_at"]) == moment
