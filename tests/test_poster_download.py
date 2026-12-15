#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:38:13.670062
Revised: 2026/12/14 03:18:59.253904

download_artwork (routers/_picture_sources.py): a custom poster picked from the
catalog is read as a stream and refused as soon as it passes the same 6 MB an
upload may have, so a body that keeps coming is never held whole in memory.
The artwork id names the picture (item 85): a bad id never reaches the network.
"""

import httpx
import pytest
from fastapi import HTTPException

from renar_backend.http_body import IMAGE_MAX_BYTES
from renar_backend.image_urls import artwork_id_for
from renar_backend.routers import _picture_sources as sources
from renar_backend.tmdb import tmdb_http

ARTWORK = artwork_id_for("/poster.jpg")


def _serve(monkeypatch, handler) -> None:
    monkeypatch.setattr(sources, "image_http_client", httpx.Client(transport=httpx.MockTransport(handler)))


def test_a_download_uses_the_image_pool_not_the_json_pool(monkeypatch):
    """Regression: the download shared the JSON pool's 20 connections, so an image
    burst could starve search and details. It now uses the image pool."""

    def refuse(request):
        raise AssertionError("the JSON pool must not carry image downloads")

    monkeypatch.setattr(tmdb_http, "http_client", httpx.Client(transport=httpx.MockTransport(refuse)))
    _serve(monkeypatch, lambda request: httpx.Response(200, content=b"jpeg"))
    assert sources.download_artwork(ARTWORK, "original") == b"jpeg"


def test_the_download_asks_for_the_size_it_was_given(monkeypatch):
    asked = []

    def answer(request):
        asked.append(str(request.url))
        return httpx.Response(200, content=b"jpeg")

    _serve(monkeypatch, answer)
    sources.download_artwork(ARTWORK, "w780")
    assert asked == [f"{tmdb_http.IMAGE_BASE}/w780/poster.jpg"]


def test_an_image_within_the_limit_comes_back_whole(monkeypatch):
    _serve(monkeypatch, lambda request: httpx.Response(200, content=b"jpeg" * 1000))
    assert sources.download_artwork(ARTWORK, "original") == b"jpeg" * 1000


def test_a_body_past_the_limit_is_refused_while_reading(monkeypatch):
    sent = []

    def endless():
        while True:
            sent.append(1)
            yield b"x" * 1_000_000

    _serve(monkeypatch, lambda request: httpx.Response(200, content=endless()))
    with pytest.raises(HTTPException) as refused:
        sources.download_artwork(ARTWORK, "original")
    assert (refused.value.status_code, refused.value.detail) == (422, "That image is too large")
    assert len(sent) <= IMAGE_MAX_BYTES // 1_000_000 + 2  # stopped, not read to the end


def test_a_missing_image_is_a_404(monkeypatch):
    _serve(monkeypatch, lambda request: httpx.Response(404))
    with pytest.raises(HTTPException) as refused:
        sources.download_artwork(ARTWORK, "original")
    assert refused.value.status_code == 404


def test_the_catalog_out_of_reach_is_a_502(monkeypatch):
    def down(request):
        raise httpx.ConnectError("down")

    _serve(monkeypatch, down)
    with pytest.raises(HTTPException) as refused:
        sources.download_artwork(ARTWORK, "original")
    assert (refused.value.status_code, refused.value.detail) == (502, "The image catalog is unavailable")


def test_an_artwork_id_that_names_no_picture_is_refused_before_any_request(monkeypatch):
    def refuse(request):
        raise AssertionError("no request for a bad artwork id")

    _serve(monkeypatch, refuse)
    for bad in ("not base64!", artwork_id_for("/notes.txt") or "bm90dGV4dA"):
        with pytest.raises(HTTPException) as refused:
            sources.download_artwork(bad, "original")
        assert refused.value.status_code == 422


def test_a_size_outside_the_list_is_a_404_before_any_request(monkeypatch):
    _serve(monkeypatch, lambda request: (_ for _ in ()).throw(AssertionError("no request")))
    with pytest.raises(HTTPException) as refused:
        sources.download_artwork(ARTWORK, "w999")
    assert refused.value.status_code == 404
