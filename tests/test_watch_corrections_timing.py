#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:28:08.025461
Revised: 2026/12/11 13:39:59.921439

Item 63: the cost of the correction triggers on a bulk mark of 500 episodes, the
measure the item names: `POST /media/{id}/episodes/bulk` with 500 episodes, timed with the
correction triggers switched off (the code before item 63) and on.

The two sides alternate after warm-up runs, so a slower moment of the machine hits both
alike, and each side is its best run: noise only ever adds time, so the fastest run is the
closest to the real cost. Each mark is undone by a bulk unmark (not timed) before the next.
The bare 500-row INSERT alone is not the measure: at about 8 ms its fixed per-statement
trigger cost is a larger share than in any request, and swings by more than the gate.
"""

import logging
import time

import pytest
from sqlalchemy import text

from renar_backend.database import SessionLocal, engine
from renar_backend.models import Episode, LibraryEntry

_log = logging.getLogger("tests.watch_corrections_timing")

pytestmark = [pytest.mark.regression, pytest.mark.timing]

BULK = 500
WARM_UP_RUNS = 2
RUNS = 7
CORRECTION_TRIGGERS = (
    "episode_watches_correction_insert",
    "episode_watches_correction_delete",
    "episode_watches_correction_update",
)


def _seed(client, headers) -> int:
    """A show of BULK episodes, each with its own runtime, in the caller's library."""
    r = client.post(
        "/media", json={"media_type": "tv_show", "title": "Timing", "total_episodes": BULK}, headers=headers
    )
    assert r.status_code == 201, r.text
    item_id = r.json()["id"]
    with SessionLocal() as db:
        title_id = db.get(LibraryEntry, item_id).title_id
        db.add_all(
            Episode(title_id=title_id, season=1, episode_number=n, runtime_minutes=50) for n in range(1, BULK + 1)
        )
        db.commit()
    return item_id


def _switch_corrections(switch: str) -> None:
    with engine.begin() as conn:
        for name in CORRECTION_TRIGGERS:
            conn.execute(text(f"ALTER TABLE episode_watches {switch} TRIGGER {name}"))


def _timed_mark(client, headers, item_id: int, *, switch: str) -> float:
    """One timed bulk mark of every episode with the corrections ENABLEd or DISABLEd, then undone."""
    _switch_corrections(switch)
    episodes = list(range(1, BULK + 1))
    started = time.perf_counter()
    r = client.post(f"/media/{item_id}/episodes/bulk", json={"season": 1, "episodes": episodes}, headers=headers)
    elapsed = time.perf_counter() - started
    assert r.status_code == 200, r.text
    undo = {"season": 1, "episodes": episodes, "watched": False}
    assert client.post(f"/media/{item_id}/episodes/bulk", json=undo, headers=headers).status_code == 200
    return elapsed


def _best_times(client, headers, item_id: int) -> tuple[float, float]:
    """The best (without, with) time over interleaved runs, after warm-up runs of both."""
    for _ in range(WARM_UP_RUNS):
        _timed_mark(client, headers, item_id, switch="DISABLE")
        _timed_mark(client, headers, item_id, switch="ENABLE")
    without, with_corrections = [], []
    for _ in range(RUNS):
        without.append(_timed_mark(client, headers, item_id, switch="DISABLE"))
        with_corrections.append(_timed_mark(client, headers, item_id, switch="ENABLE"))
    return min(without), min(with_corrections)


def test_a_bulk_mark_of_500_episodes_is_at_most_20_percent_slower_with_the_corrections(client, alice):
    _, headers = alice
    item_id = _seed(client, headers)
    try:
        without, with_corrections = _best_times(client, headers, item_id)
    finally:
        _switch_corrections("ENABLE")
    _log.info("bulk %d: without corrections %.4fs, with corrections %.4fs", BULK, without, with_corrections)
    assert with_corrections <= without * 1.2
