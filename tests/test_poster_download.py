#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:38:13.670062
Revised: 2026/12/08 21:41:27.072602

fetch_poster_bytes (routers/tmdb.py): a custom poster picked from TMDB is
read as a stream and refused as soon as it passes the same 6 MB an upload
may have, so a body that keeps coming is never held whole in memory.
"""

import httpx
import pytest
from fastapi import HTTPException

from renar_backend.routers import tmdb as tmdb_router
from renar_backend.tmdb import tmdb_http

URL = "https://image.tmdb.org/t/p/original/poster.jpg"


def _serve(monkeypatch, handler) -> None:
    monkeypatch.setattr(tmdb_router, "image_http_client", httpx.Client(transport=httpx.MockTransport(handler)))


def test_a_poster_download_uses_the_image_pool_not_the_json_pool(monkeypatch):
    """Regression: the download shared the JSON pool's 20 connections, so an image
    burst could starve search and details. It now uses the image pool."""

    def refuse(request):
        raise AssertionError("the JSON pool must not carry image downloads")

    monkeypatch.setattr(tmdb_http, "http_client", httpx.Client(transport=httpx.MockTransport(refuse)))
    _serve(monkeypatch, lambda request: httpx.Response(200, content=b"jpeg"))
    assert tmdb_router.fetch_poster_bytes(URL) == b"jpeg"


def test_an_image_within_the_limit_comes_back_whole(monkeypatch):
    _serve(monkeypatch, lambda request: httpx.Response(200, content=b"jpeg" * 1000))
    assert tmdb_router.fetch_poster_bytes(URL) == b"jpeg" * 1000


def test_a_body_past_the_limit_is_refused_while_reading(monkeypatch):
    sent = []

    def endless():
        while True:
            sent.append(1)
            yield b"x" * 1_000_000

    _serve(monkeypatch, lambda request: httpx.Response(200, content=endless()))
    with pytest.raises(HTTPException) as refused:
        tmdb_router.fetch_poster_bytes(URL)
    assert (refused.value.status_code, refused.value.detail) == (422, "That image is too large")
    assert len(sent) <= tmdb_router.POSTER_DOWNLOAD_MAX_BYTES // 1_000_000 + 2  # stopped, not read to the end


def test_a_missing_image_is_a_404(monkeypatch):
    _serve(monkeypatch, lambda request: httpx.Response(404))
    with pytest.raises(HTTPException) as refused:
        tmdb_router.fetch_poster_bytes(URL)
    assert refused.value.status_code == 404


def test_tmdb_out_of_reach_is_a_502(monkeypatch):
    def down(request):
        raise httpx.ConnectError("down")

    _serve(monkeypatch, down)
    with pytest.raises(HTTPException) as refused:
        tmdb_router.fetch_poster_bytes(URL)
    assert refused.value.status_code == 502
