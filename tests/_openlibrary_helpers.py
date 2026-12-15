#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:43:17.546237
Revised: 2026/12/14 18:06:26.134816

A stand-in for Open Library's HTTP clients (openlibrary/openlibrary_http.py):
answers by path from a dict of recorded JSON, counts the calls, and can fail
on demand. Every test that needs Open Library installs one with
``fake_openlibrary``; anything not recorded answers 404.
"""

import httpx
import pytest

from renar_backend.openlibrary import openlibrary_http

WORK = "OL66554W"
# Trimmed copies of real Open Library answers (fetched 2026-12-10).
SEARCH_DOC = {
    "key": f"/works/{WORK}",
    "title": "Pride and Prejudice",
    "author_name": ["Jane Austen"],
    "author_key": ["OL21594A"],
    "first_publish_year": 1813,
    "cover_i": 14348537,
    "number_of_pages_median": 351,
    "language": ["eng", "spa"],
}
WORK_JSON = {
    "key": f"/works/{WORK}",
    "title": "Pride and Prejudice",
    "description": {"type": "/type/text", "value": "Pride and Prejudice is an 1813 novel of manners."},
    "subjects": ["Love stories", "Sisters", "England -- Fiction"],
    "covers": [14348537],
}


class FakeOpenLibrary:
    """``get(url, params=..., headers=...)`` like httpx.Client's."""

    def __init__(self) -> None:
        self.json: dict[str, object] = {}
        self.bytes: dict[str, bytes] = {}
        self.calls: list[tuple[str, dict]] = []
        self.status: int | None = None  # every answer has this status when set
        self.error: Exception | None = None  # every request raises this when set

    def get(self, url, params=None, headers=None):
        self.calls.append((url, dict(params or {})))
        if self.error is not None:
            raise self.error
        request = httpx.Request("GET", url)
        path = url.split(".org", 1)[1]
        if self.status is not None:
            return httpx.Response(self.status, request=request)
        if path in self.bytes:
            return httpx.Response(200, content=self.bytes[path], request=request)
        if path in self.json:
            return httpx.Response(200, json=self.json[path], request=request)
        return httpx.Response(404, request=request)

    def build_request(self, method, url, **kwargs):
        # the params as the caller gave them (ints stay ints), kept beside the URL
        params = dict(kwargs.get("params") or {})
        return httpx.Request(method, url, params=params, headers=kwargs.get("headers"), extensions={"params": params})

    def send(self, request, stream=False):
        """The streamed protocol the covers and JSON use: answered the same way as ``get``."""
        params = request.extensions.get("params", dict(request.url.params))
        return self.get(str(request.url.copy_with(query=None)), params=params)

    def paths(self) -> list[str]:
        return [url.split(".org", 1)[1] for url, _ in self.calls]

    def record_work(self, doc: dict = SEARCH_DOC, work: dict = WORK_JSON) -> None:
        """The work JSON and its search doc (the search answers every query with it)."""
        work_id = doc["key"].removeprefix("/works/")
        self.json[f"/works/{work_id}.json"] = work
        self.json["/search.json"] = {"docs": [doc]}


@pytest.fixture
def fake_openlibrary(monkeypatch) -> FakeOpenLibrary:
    fake = FakeOpenLibrary()
    monkeypatch.setattr(openlibrary_http, "http_client", fake)
    monkeypatch.setattr(openlibrary_http, "image_http_client", fake)
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    return fake
