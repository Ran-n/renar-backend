#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 08:46:02.513075
Revised: 2026/12/15 09:22:15.422430

A Renar-export import keeps one first watch per scope: a file's first watch for a
scope that already has one is stored as a rewatch, and the existing first watch stays.
"""

from datetime import UTC, datetime

import pytest
from _catalog_helpers import catalog_title_id
from test_renar_import import _wait_for_ready
from test_watch_origin import _library_archive

from renar_backend.database import SessionLocal
from renar_backend.models import WatchEvent

pytestmark = pytest.mark.regression

FIRST = "2016-05-05T10:00:00+00:00"
LATER = "2017-05-05T10:00:00+00:00"


def _film_row(ref: str, watch_events: list[dict]) -> dict:
    return {"source": "films", "title": "First Twice", "ref": ref, "status": "completed", "watch_events": watch_events}


def _event(watched_at: str, *, first: bool) -> dict:
    return {
        "season": None,
        "episode": None,
        "rating": None,
        "watched_at": watched_at,
        "is_first_watch": first,
        "date_origin": "imported",
    }


def _import(client, headers, rows: list[dict]) -> None:
    r = client.post(
        "/import", files={"file": ("x.7z", _library_archive(rows), "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, headers)["error"] is None


def _film_events(client, headers, ref: int) -> list[tuple[datetime, bool | None]]:
    item = client.get(f"/media/by-title/{catalog_title_id('film', ref)}", headers=headers).json()
    with SessionLocal() as db:
        rows = db.query(WatchEvent).filter(WatchEvent.media_item_id == item["id"]).order_by(WatchEvent.watched_at)
        return [(e.watched_at.astimezone(UTC).replace(tzinfo=None), e.is_initial) for e in rows]


def test_two_first_watches_of_one_film_in_a_file_leave_one_first_watch(client, alice):
    """Regression: each file row marked as a first watch became an initial event, so a film with two
    of them had two first watches, and the readers take one."""
    _, headers = alice
    _import(client, headers, [_film_row("970", [_event(FIRST, first=True), _event(LATER, first=True)])])

    assert _film_events(client, headers, 970) == [
        (datetime(2016, 5, 5, 10), True),
        (datetime(2017, 5, 5, 10), None),
    ]


def test_a_file_first_watch_for_a_film_with_a_first_watch_is_a_rewatch(client, alice):
    """Regression: a film already holding its first watch (from an earlier import) got a second one
    when a later file marked a different moment as first. The existing first watch stays, and the
    file's watch is kept as a rewatch."""
    _, headers = alice
    _import(client, headers, [_film_row("971", [_event(FIRST, first=True)])])
    _import(client, headers, [_film_row("971", [_event(LATER, first=True)])])

    assert _film_events(client, headers, 971) == [
        (datetime(2016, 5, 5, 10), True),
        (datetime(2017, 5, 5, 10), None),
    ]
