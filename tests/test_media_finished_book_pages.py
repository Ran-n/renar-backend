#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:42:43.447835
Revised: 2026/12/14 18:25:15.286042

A book that is finished has read its whole known length, whichever PATCH makes
it so or moves its length afterwards. Regression: a later PATCH that raised
edition_pages (or changed the edition) left a completed book under 100%.
"""

import pytest

pytestmark = pytest.mark.regression


def _named(**fields) -> dict:
    return {"media_type": "book", "title": "Pride and Prejudice", **fields}


def _add(client, headers, body: dict) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _patch(client, headers, entry_id: int, *, body: dict) -> dict:
    r = client.patch(f"/media/{entry_id}", json=body, headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def test_a_later_edition_pages_raise_on_a_finished_book_refills_it(client, alice):
    _, headers = alice
    entry = _add(client, headers, _named(page_count=480, status="completed", edition_pages=300))
    assert (entry["pages_read"], entry["progress_percent"]) == (300, 100)
    out = _patch(client, headers, entry["id"], body={"edition_pages": 400})
    assert (out["pages_read"], out["pages_total"], out["progress_percent"]) == (400, 400, 100)


def test_a_later_edition_pages_on_a_finished_book_with_a_title_count_refills_it(client, alice):
    _, headers = alice
    entry = _add(client, headers, _named(page_count=480, status="watching", pages_read=480))
    _patch(client, headers, entry["id"], body={"status": "completed"})
    out = _patch(client, headers, entry["id"], body={"edition_pages": 500})
    assert (out["pages_read"], out["progress_percent"]) == (500, 100)
