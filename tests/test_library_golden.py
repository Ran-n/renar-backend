#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.855507
Revised: 2026/12/23 18:34:40.152818

The library.json contract (item 61): a checked-in golden file, built from hand-made fixed
rows, pins every watch field the export writes (dates, clocks, origins, places, status
history). The export must equal it, the file must still parse, and it must restore into a
fresh account and export back to itself. Only `added_at` and `updated_at`, the moments the
rows were written, are left out of the comparison, and every date is compared in UTC: the
export writes them in the database session's time zone, which is the machine's.

Regenerate after an intentional format change with UPDATE_GOLDEN=1, and review the diff.
"""

import io
import json
import os
from datetime import UTC, datetime
from pathlib import Path

import py7zr
import pytest
from sqlalchemy import update
from test_renar_import import _register_and_login, _wait_for_ready

from renar_backend.database import SessionLocal
from renar_backend.models import (
    DateOrigin,
    EpisodeWatch,
    LibraryEntry,
    MediaType,
    StatusChange,
    StreamingProvider,
    Title,
    User,
    WatchEvent,
    WatchScreen,
    WatchStatus,
)
from renar_backend.users import export_format
from renar_backend.users.export_library import library, library_entries

pytestmark = [pytest.mark.contract, pytest.mark.regression]

GOLDEN = Path(__file__).parent / "golden" / "export_v3" / "library.json"
VOLATILE = ("added_at", "updated_at")
NETFLIX = 8


def _at(day: int, hour: int = 20) -> datetime:
    return datetime(2024, 3, day, hour, 0, tzinfo=UTC)


def _film(db, user_id: int) -> None:
    title = Title(media_type=MediaType.film, tmdb_id=9101, title="Golden Film", year=1999, runtime_minutes=120)
    db.add(title)
    db.flush()
    entry = LibraryEntry(user_id=user_id, title_id=title.id, status=WatchStatus.completed, rating=80)
    db.add(entry)
    db.flush()
    db.add_all([
        WatchEvent(
            media_item_id=entry.id,
            watched_at=_at(1),
            is_initial=True,
            rating=70,
            utc_offset_minutes=60,
            date_origin=DateOrigin.imported,
            screen=WatchScreen.cinema,
        ),
        WatchEvent(
            media_item_id=entry.id,
            watched_at=_at(9),
            rating=80,
            utc_offset_minutes=-300,
            date_origin=DateOrigin.edited,
            provider_id=NETFLIX,
        ),
    ])
    entry.last_watched_at = _at(9)


def _show(db, user_id: int) -> None:
    title = Title(media_type=MediaType.tv_show, tmdb_id=9102, title="Golden Show", total_episodes=3)
    db.add(title)
    db.flush()
    entry = LibraryEntry(
        user_id=user_id,
        title_id=title.id,
        status=WatchStatus.watching,
        episodes_watched=2,
        current_season=1,
        current_episode=2,
    )
    db.add(entry)
    db.flush()
    db.add_all([
        EpisodeWatch(
            media_item_id=entry.id,
            season=1,
            episode=1,
            rating=60,
            watched_at=_at(2),
            utc_offset_minutes=120,
            date_origin=DateOrigin.marked,
            provider_id=NETFLIX,
        ),
        EpisodeWatch(
            media_item_id=entry.id,
            season=1,
            episode=2,
            watched_at=_at(3),
            date_origin=DateOrigin.bulk,
            screen=WatchScreen.tv,
            provider_id=NETFLIX,
        ),
    ])
    entry.last_watched_at = _at(3)


def _seed(user_id: int) -> None:
    """The fixed rows; status history dates are set after the trigger wrote them."""
    with SessionLocal() as db:
        db.merge(StreamingProvider(id=NETFLIX, name="Netflix", logo_path=None))
        _film(db, user_id)
        _show(db, user_id)
        db.flush()
        entries = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id)
        for entry in entries:
            db.execute(update(StatusChange).where(StatusChange.media_item_id == entry.id).values(changed_at=_at(1, 8)))
        db.commit()


def _in_utc(value):
    """The value with every ISO date-time inside it written in UTC."""
    if isinstance(value, dict):
        return {k: _in_utc(v) for k, v in value.items()}
    if isinstance(value, list):
        return [_in_utc(v) for v in value]
    if isinstance(value, str) and len(value) >= 25 and value[10:11] == "T":
        return datetime.fromisoformat(value).astimezone(UTC).isoformat()
    return value


def _export(user_id: int) -> list[dict]:
    with SessionLocal() as db:
        rows = library(library_entries(db.get(User, user_id), db))
    stable = [{k: v for k, v in row.items() if k not in VOLATILE} for row in rows]
    return _in_utc(
        json.loads(
            json.dumps(sorted(stable, key=lambda row: (row["source"], row["ref"] or "", row["title"])), default=str)
        )
    )


def _golden() -> list[dict]:
    return json.loads(GOLDEN.read_text(encoding="utf-8"))


def test_the_export_equals_the_golden_file(client, alice):
    user, _ = alice
    _seed(user["id"])
    exported = _export(user["id"])
    if os.environ.get("UPDATE_GOLDEN") == "1":
        GOLDEN.parent.mkdir(exist_ok=True)
        GOLDEN.write_text(json.dumps(exported, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    assert exported == _golden()


def _as_imported(value: object) -> object:
    """The golden library after an import: a tapped watch is an imported one there, all the rest is the same."""
    if isinstance(value, list):
        return [_as_imported(v) for v in value]
    if not isinstance(value, dict):
        return value
    taps = {"date_origin": "imported"} if value.get("date_origin") == "marked" else {}
    return {key: _as_imported(v) for key, v in value.items()} | taps


def test_the_golden_file_restores_into_a_fresh_account_and_exports_back_to_itself(client, alice):
    golden = _golden()
    with SessionLocal() as db:
        db.merge(StreamingProvider(id=NETFLIX, name="Netflix", logo_path=None))
        db.commit()
    headers = _register_and_login(client, "golden_restore")
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        zf.writestr("{}", "profile.json")
        zf.writestr(json.dumps(golden), "library.json")
    r = client.post(
        "/import", files={"file": ("renar-export.7z", buf.getvalue(), "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, headers)["error"] is None
    user_id = client.get("/auth/me", headers=headers).json()["id"]
    assert _export(user_id) == _as_imported(golden)
