#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:27.224991
Revised: 2026/12/15 12:12:39.598123

Upstream JSON answers have a ceiling (catalog slice, http_body.JSON_MAX_BYTES):
an Open Library or Wikidata body past it is read no further and is the
module's Unavailable error, as a body that isn't JSON is. The ceiling is
lowered here so a small body exceeds it.
"""

import logging

import httpx
import pytest

from renar_backend.openlibrary import openlibrary_http
from renar_backend.openlibrary.openlibrary_http import OpenLibraryUnavailable
from renar_backend.wikidata import wikidata_http
from renar_backend.wikidata.wikidata_http import WikidataUnavailable

pytestmark = pytest.mark.regression

PATH = "/works/OL1W.json"
LIMIT = 200


def _json_over(limit: int) -> bytes:
    return b'{"title": "' + b"x" * limit + b'"}'


class _StreamingWikidata:
    """Answers every query with ``body``; counts the bytes handed out."""

    def __init__(self, body: bytes) -> None:
        self.body = body
        self.status = 200

    def build_request(self, method, url, **kwargs):
        return httpx.Request(method, url, params=kwargs.get("params"), headers=kwargs.get("headers"))

    def send(self, request, stream=False):
        return httpx.Response(self.status, content=self.body, request=request)


@pytest.fixture
def small_limit(monkeypatch):
    monkeypatch.setattr(openlibrary_http, "JSON_MAX_BYTES", LIMIT)
    monkeypatch.setattr(wikidata_http, "JSON_MAX_BYTES", LIMIT)


def test_an_open_library_body_under_the_ceiling_is_read(fake_openlibrary, small_limit):
    fake_openlibrary.json[PATH] = {"title": "short"}
    assert openlibrary_http.openlibrary_get(PATH, cache=False) == {"title": "short"}


def test_an_open_library_body_over_the_ceiling_is_unavailable_and_logged(fake_openlibrary, small_limit, caplog):
    fake_openlibrary.bytes[PATH] = _json_over(LIMIT)
    with (
        caplog.at_level(logging.WARNING, logger="renar_backend.openlibrary.openlibrary_http"),
        pytest.raises(OpenLibraryUnavailable),
    ):
        openlibrary_http.openlibrary_get(PATH, cache=False)
    assert f"over {LIMIT} bytes" in caplog.text


def test_a_wikidata_body_over_the_ceiling_is_unavailable(monkeypatch, small_limit, caplog):
    monkeypatch.setattr(wikidata_http, "http_client", _StreamingWikidata(_json_over(LIMIT)))
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    with (
        caplog.at_level(logging.WARNING, logger="renar_backend.wikidata.wikidata_http"),
        pytest.raises(WikidataUnavailable),
    ):
        wikidata_http.sparql("SELECT 1")
    assert f"over {LIMIT} bytes" in caplog.text


def test_a_wikidata_body_under_the_ceiling_is_read(monkeypatch, small_limit):
    body = b'{"results": {"bindings": [{"work": {"type": "literal", "value": "OL1W"}}]}}'
    monkeypatch.setattr(wikidata_http, "http_client", _StreamingWikidata(body))
    assert wikidata_http.sparql("SELECT 2") == [{"work": "OL1W"}]


class _Endless(httpx.SyncByteStream):
    """A JSON body that never ends; ``sent`` counts the chunks read from it."""

    def __init__(self) -> None:
        self.sent = 0

    def __iter__(self):
        yield b'{"results": {"bindings": ['
        while True:
            self.sent += 1
            yield b" " * 1000


def test_an_endless_wikidata_body_is_cut_off_after_the_ceiling(monkeypatch, small_limit):
    stream = _Endless()
    client = httpx.Client(transport=httpx.MockTransport(lambda request: httpx.Response(200, stream=stream)))
    monkeypatch.setattr(wikidata_http, "http_client", client)
    with pytest.raises(WikidataUnavailable):
        wikidata_http.sparql("SELECT 3")
    assert stream.sent <= LIMIT // 1000 + 2  # stopped at the ceiling, not read to the end


def test_an_endless_open_library_body_is_cut_off_after_the_ceiling(monkeypatch, small_limit):
    stream = _Endless()
    client = httpx.Client(transport=httpx.MockTransport(lambda request: httpx.Response(200, stream=stream)))
    monkeypatch.setattr(openlibrary_http, "http_client", client)
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    with pytest.raises(OpenLibraryUnavailable):
        openlibrary_http.openlibrary_get("/works/OL9W.json", cache=False)
    assert stream.sent <= LIMIT // 1000 + 2


class _CutOff(httpx.SyncByteStream):
    """A body the connection drops partway through."""

    def __iter__(self):
        yield b'{"title": "par'
        raise httpx.ReadError("connection reset mid-body")


def _cut_off_response() -> httpx.Response:
    return httpx.Response(200, stream=_CutOff(), request=httpx.Request("GET", "https://example.invalid/x"))


def test_an_open_library_body_cut_off_mid_read_is_unavailable(caplog):
    with caplog.at_level(logging.WARNING), pytest.raises(OpenLibraryUnavailable):
        openlibrary_http._json_body(_cut_off_response(), PATH)
    assert "body cut off" in caplog.text


def test_an_open_library_cover_cut_off_mid_read_is_unavailable(monkeypatch, caplog):
    monkeypatch.setattr(openlibrary_http, "_open", lambda *args, **kwargs: _cut_off_response())
    with caplog.at_level(logging.WARNING), pytest.raises(OpenLibraryUnavailable):
        openlibrary_http.cover_bytes(7, "M")
    assert "cut off" in caplog.text


def test_a_wikidata_body_cut_off_mid_read_is_unavailable(caplog):
    with caplog.at_level(logging.WARNING), pytest.raises(WikidataUnavailable):
        wikidata_http._body(_cut_off_response())
    assert "Wikidata body cut off" in caplog.text
