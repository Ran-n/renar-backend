#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:57:48.509476
Revised: 2026/12/14 18:57:49.549686

Home's Watch Next page when an entry it ranked changes between the ranking
read and the entries read: the page leaves that entry off instead of failing.
"""

from renar_backend.catalog.watch_next import watch_next_page
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, Title, WatchStatus


def _add(client, headers, **kwargs) -> dict:
    payload = {"media_type": "tv_show", "status": "watching"} | kwargs
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


class _GoneBeforeTheRead:
    """The base query as watch_next_page sees it, with one entry already gone for the read that
    follows the ranking (the ranked ids are read first, then the entries)."""

    def __init__(self, query, gone_id: int) -> None:
        self._query = query
        self._gone_id = gone_id
        self._filters = 0

    @property
    def session(self):
        return self._query.session

    def filter(self, *criteria):
        self._filters += 1
        query = self._query.filter(*criteria)
        return query.filter(LibraryEntry.id != self._gone_id) if self._filters == 2 else query


def test_an_entry_gone_between_the_ranking_and_the_read_is_left_off_the_page(client, alice):
    """Home's page must not fail with a KeyError when an entry it ranked changed status or was deleted
    before the page's entries were read: the page simply omits it."""
    user, headers = alice
    kept = _add(client, headers, media_type="film", title="Kept film", status="watching")
    gone = _add(client, headers, media_type="film", title="Gone film", status="watching")
    with SessionLocal() as db:
        base = (
            db.query(LibraryEntry)
            .join(Title, Title.id == LibraryEntry.title_id)
            .filter(LibraryEntry.user_id == user["id"], LibraryEntry.status == WatchStatus.watching)
        )
        page = watch_next_page(_GoneBeforeTheRead(base, gone["id"]), 0, 10)
    assert [entry.id for entry in page] == [kept["id"]]
