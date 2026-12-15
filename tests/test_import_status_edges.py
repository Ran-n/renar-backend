#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 12:59:40.945210
Revised: 2026/12/14 03:05:56.638003

Status history and the Renar import: the rarer branches.

The whole history listed without a limit, dating the status of an entry with no
rows, and the import's per-row refusals (a streaming watch with no usable service,
watch events over the limit, a date without a time zone).
"""

from collections import Counter
from datetime import UTC, datetime

import pytest

from renar_backend.catalog import status_history
from renar_backend.database import SessionLocal
from renar_backend.models import WatchEvent, WatchPlace
from renar_backend.users import renar_import_watches
from renar_backend.users.renar_import_run import ImportRun

OLD = datetime(2015, 6, 1, 20, 0, tzinfo=UTC)


def _film(client, headers) -> int:
    r = client.post("/media", json={"media_type": "film", "title": "Edge Film"}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


# ---------------------------------------------------------------------------
# status_history
# ---------------------------------------------------------------------------


def test_the_whole_status_history_is_listed_without_a_limit(client, alice):
    film_id = _film(client, alice[1])
    with SessionLocal() as db:
        assert len(status_history.history_newest_first(db, film_id)) == 1


def test_dating_the_status_of_an_entry_with_no_rows_only_warns(caplog):
    with SessionLocal() as db:
        status_history.date_latest_status(db, 2_147_483_647, OLD)
    assert "no status row to date" in caplog.text


# ---------------------------------------------------------------------------
# renar_import
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("provider_id", [True, "8", 0])
def test_an_imported_streaming_watch_without_a_usable_service_becomes_other(provider_id):
    dropped: Counter[str] = Counter()
    row = {"place": "streaming", "provider_id": provider_id}
    with SessionLocal() as db:
        assert renar_import_watches._place_and_service(db, row, dropped) == (WatchPlace.other, None)
    assert dropped == {"streaming watches without a usable service": 1}


def _run_with_rewatches(rewatches: int) -> ImportRun:
    return ImportRun(user_id=0, summary={}, report=lambda **fields: None, rewatches_left=rewatches)


def test_imported_watch_events_stop_at_the_limit_and_take_utc_for_a_naive_date(client, alice):
    film_id = _film(client, alice[1])
    rows = [{"watched_at": "2020-01-01T20:00:00"}, {"watched_at": "2020-01-02T20:00:00+00:00"}]
    dropped: Counter[str] = Counter()
    with SessionLocal() as db:
        assert renar_import_watches.WatchImport(db, _run_with_rewatches(1), dropped).events(film_id, rows) == 1
        db.flush()
        added = db.query(WatchEvent).filter_by(media_item_id=film_id).one()
        assert added.watched_at == datetime(2020, 1, 1, 20, 0, tzinfo=UTC)
        db.rollback()
    assert dropped == {"watch events over the import limit": 1}
