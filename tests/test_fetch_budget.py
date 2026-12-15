#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:41:51.857642
Revised: 2026/12/14 03:18:59.345025

media/fetch_budget.py and its use by the public TMDB image proxy: a caller
can't make the server fetch and keep unlimited new images, and a name TMDB
404s is asked once, not on every request.
"""

from contextlib import contextmanager
from types import SimpleNamespace

import pytest

from renar_backend.image_urls import artwork_id_for
from renar_backend.media.fetch_budget import FetchBudget, MissCache
from renar_backend.routers import _picture_sources, catalog_images


def _image(name: str) -> str:
    """The catalog picture a file name stands for, at the w342 size."""
    return f"/images/artwork/{artwork_id_for('/' + name)}?size=w342"


def test_a_budget_refuses_past_its_limit_and_refills_with_time():
    budget = FetchBudget(limit=2, window=10)
    assert budget.take("client-a", now=0) and budget.take("client-a", now=1)
    assert not budget.take("client-a", now=2)
    assert budget.take("client-b", now=2)  # per client address
    assert budget.take("client-a", now=10.5)  # the first fetch left the window


def test_a_budget_forgets_the_oldest_callers_past_its_size():
    budget = FetchBudget(limit=1, window=100, max_tracked=2)
    for ip in ("a", "b", "c"):
        assert budget.take(ip, now=0)
    assert budget.take("a", now=1)  # "a" was forgotten, so its budget is whole again
    budget.clear()
    assert budget.take("b", now=1)


def test_a_miss_is_remembered_until_it_expires_or_is_pushed_out():
    misses = MissCache(ttl=60, size=2)
    misses.add("x")
    assert "x" in misses and "y" not in misses
    misses.add("old", now=-120)
    assert "old" not in misses  # expired
    misses.add("y")
    misses.add("z")
    assert "x" not in misses and "y" in misses and "z" in misses
    misses.clear()
    assert "y" not in misses


class _Answer:
    def __init__(self, status_code: int, content: bytes = b""):
        self.status_code, self.content = status_code, content

    def iter_bytes(self):
        yield self.content


def _streamed(get):
    """A client whose streamed GET answers what ``get`` answers."""

    @contextmanager
    def stream(method, url, **kwargs):
        yield get(url, **kwargs)

    return SimpleNamespace(stream=stream)


@pytest.fixture
def tmdb_calls(monkeypatch):
    calls = []

    def fake_get(url, **_kw):
        calls.append(url)
        return _Answer(404) if "missing" in url else _Answer(200, b"\x89PNG fake")

    monkeypatch.setattr(_picture_sources, "image_http_client", _streamed(fake_get))
    return calls


def test_tmdb_is_asked_once_about_a_missing_image(client, tmdb_calls):
    for _ in range(3):
        assert client.get(_image("missing.jpg")).status_code == 404
    assert len(tmdb_calls) == 1


def test_new_images_past_the_budget_are_refused_cached_ones_still_served(client, tmdb_calls, monkeypatch):
    monkeypatch.setattr(catalog_images, "_fetches", FetchBudget(limit=2, window=3600))
    assert client.get(_image("a.png")).status_code == 200
    assert client.get(_image("b.png")).status_code == 200
    refused = client.get(_image("c.png"))
    assert refused.status_code == 429 and refused.headers["Retry-After"] == "600"
    assert client.get(_image("a.png")).status_code == 200  # from the store: free
    assert len(tmdb_calls) == 2


def test_exempt_ips_have_no_image_budget(client, tmdb_calls, monkeypatch):
    monkeypatch.setattr(catalog_images, "_fetches", FetchBudget(limit=0, window=3600))
    exempt = SimpleNamespace(exempt_ips=["testclient"], trust_proxy_headers=False)
    monkeypatch.setattr(catalog_images.site_settings, "snapshot", lambda: exempt)
    assert client.get(_image("a.png")).status_code == 200


def test_a_tmdb_server_error_is_not_remembered_as_missing(client, monkeypatch):
    calls = []

    def failing(url, **_kw):
        calls.append(url)
        return _Answer(500)

    monkeypatch.setattr(_picture_sources, "image_http_client", _streamed(failing))
    for _ in range(2):
        assert client.get(_image("flaky.jpg")).status_code == 404
    assert len(calls) == 2  # asked again: only a 404 means the name doesn't exist
