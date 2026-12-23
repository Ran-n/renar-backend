#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 22:11:36.185046
Revised: 2026/12/23 16:13:26.431015

The test-only upstream fakes answer every path they don't know with a 404, and the test server wires the TMDB
fake in only when ITEST_FAKE_TMDB=1: the edges test_test_tmdb.py and test_test_upstreams.py don't reach.
"""

import os
import subprocess
import sys

import httpx
import pytest

from renar_backend import _test_server, _test_tmdb, _test_upstreams
from renar_backend import _test_tmdb_series as series
from renar_backend.openlibrary import openlibrary_http
from renar_backend.tmdb import tmdb_http


def _tmdb(path: str, host: str = "api.themoviedb.org") -> httpx.Response:
    return _test_tmdb.handle(httpx.Request("GET", f"https://{host}{path}"))


def _open_library(path: str) -> httpx.Response:
    return _test_upstreams.handle(httpx.Request("GET", f"https://openlibrary.org{path}"))


def test_a_kind_with_no_id_is_not_found():
    assert _tmdb("/3/movie").status_code == 404


def test_a_title_answers_its_watch_providers_with_no_regions():
    assert _tmdb("/3/movie/900101/watch/providers").json() == {"id": 900101, "results": {}}


def test_another_host_is_not_found():
    assert _tmdb("/3/movie/900101", host="example.org").status_code == 404


@pytest.mark.parametrize("tail", ["season/1/episode/1", "credits"])
def test_a_series_path_that_is_not_a_season_answer_is_none(tail):
    assert series.season_route(tail) is None


def test_install_points_both_tmdb_clients_at_the_fake(monkeypatch):
    monkeypatch.setattr(tmdb_http, "http_client", None)
    monkeypatch.setattr(tmdb_http, "image_http_client", None)
    _test_tmdb.install()
    assert tmdb_http.http_client.get("https://api.themoviedb.org/3/movie/900101").status_code == 200
    assert tmdb_http.image_http_client.get("https://example.org/x").status_code == 404


def test_an_unknown_path_under_a_work_is_not_found():
    assert _open_library("/works/OL100W/ratings.json").status_code == 404


@pytest.mark.parametrize(("path", "status"), [("/books/OL100M.json", 200), ("/books/OL999M.json", 404)])
def test_an_edition_is_found_by_its_id(path, status):
    response = _open_library(path)
    assert response.status_code == status
    if status == 200:
        assert response.json()["key"].endswith("OL100M")


def test_an_unknown_open_library_path_is_not_found():
    assert _open_library("/authors/OL1A.json").status_code == 404


@pytest.mark.parametrize(("flag", "wired"), [("1", True), ("", False)])
def test_the_test_server_wires_the_tmdb_fake_only_when_asked(monkeypatch, flag, wired):
    monkeypatch.setenv("ITEST_FAKE_TMDB", flag)
    calls = []
    monkeypatch.setattr(_test_tmdb, "install", lambda: calls.append("install"))
    monkeypatch.setattr(_test_tmdb, "register_routes", lambda app: calls.append("routes"))
    monkeypatch.setattr(_test_upstreams, "install", lambda: calls.append("upstreams"))
    monkeypatch.setattr(openlibrary_http, "http_client", openlibrary_http.http_client)
    _test_server._install_fake_upstreams()
    for name in ("_register_schema_route", "_register_user_routes", "_register_library_routes"):
        monkeypatch.setattr(_test_server, name, lambda *a: None)
    for name in ("_register_review_routes", "_register_authenticator_routes", "_register_tester_route"):
        monkeypatch.setattr(_test_server, name, lambda *a: None)
    _test_server._register_test_routes(None, "schema")
    assert calls == (["upstreams", "install", "routes"] if wired else ["upstreams"])


DEFAULT_TEST_DB = "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska"


@pytest.mark.parametrize(
    ("override", "expected"),
    [
        (None, DEFAULT_TEST_DB),
        ("postgresql+psycopg://u:p@192.0.2.9:5433/elsewhere", "postgresql+psycopg://u:p@192.0.2.9:5433/elsewhere"),
    ],
    ids=["default", "overridden"],
)
def test_the_test_database_url_can_be_overridden_by_an_env_var(override, expected):
    """RENAR_TEST_DATABASE_URL points the test server at another Postgres; without it the built-in default stays.
    Checked in a child process, since the server's module reads the variable when it is imported."""
    env = {key: value for key, value in os.environ.items() if key != "RENAR_TEST_DATABASE_URL"}
    if override is not None:
        env["RENAR_TEST_DATABASE_URL"] = override
    code = "from renar_backend import _test_server; print(_test_server._PG_BASE_URL)"
    done = subprocess.run(
        [sys.executable, "-c", code], env=env, capture_output=True, text=True, check=True, timeout=120
    )
    assert done.stdout.strip() == expected
