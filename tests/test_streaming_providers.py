#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:24:01.673372
Revised: 2026/12/24 20:21:42.172067

Item 66: GET /streaming/providers (TMDB's movie and TV lists merged by id, in display order,
kept 24 hours) and ensure_provider, which stores a service an import names."""

import threading
from types import SimpleNamespace

import pytest
from _waits import PATIENCE_S
from fastapi import HTTPException

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import StreamingProvider
from renar_backend.tmdb import watch_providers
from renar_backend.tmdb.own_services import OWN_SERVICES

pytestmark = pytest.mark.regression

MOVIE_LIST = {
    "results": [
        {"provider_id": 8, "provider_name": "Netflix", "logo_path": "/n.png", "display_priority": 3},
        {"provider_id": 350, "provider_name": "Apple TV", "logo_path": "/a.png", "display_priority": 9},
    ]
}
TV_LIST = {
    "results": [
        {"provider_id": 8, "provider_name": "Netflix", "logo_path": "/n.png", "display_priority": 1},
        {"provider_id": 337, "provider_name": "Disney Plus", "logo_path": "/d.png", "display_priority": 2},
        {"provider_id": "bad", "provider_name": "Broken", "display_priority": 0},
        "junk",
    ]
}


@pytest.fixture(autouse=True)
def _fresh_cache():
    watch_providers._cached = None
    yield
    watch_providers._cached = None


def _lists(monkeypatch, movie=MOVIE_LIST, tv=TV_LIST) -> list[str]:
    asked: list[str] = []

    def fake_get(path, params=None):
        asked.append(path)
        return movie if path.endswith("/movie") else tv

    monkeypatch.setattr(watch_providers, "tmdb_get", fake_get)
    return asked


def test_movie_and_tv_lists_merge_by_id_in_display_priority_order(client, alice, monkeypatch):
    _lists(monkeypatch)
    providers = watch_providers.all_providers()
    assert [(p.id, p.name, p.display_priority) for p in providers] == [
        (8, "Netflix", 1),
        (337, "Disney Plus", 2),
        (350, "Apple TV", 9),
    ]


def test_an_expired_cache_is_refetched_once_for_concurrent_callers(monkeypatch):
    """Regression: every caller finding the cache expired fetched both lists again at once."""
    asked = _lists(monkeypatch)
    real_fetch, real_fresh = watch_providers._fetch, watch_providers._fresh
    looks = threading.Semaphore(0)

    def counted_fresh():
        fresh = real_fresh()
        looks.release()
        return fresh

    def held_fetch():
        # Every caller looks once and finds nothing, and the one fetching looks again: only then is the fetch let go.
        assert all(looks.acquire(timeout=PATIENCE_S) for _ in range(9))
        return real_fetch()

    monkeypatch.setattr(watch_providers, "_fresh", counted_fresh)
    monkeypatch.setattr(watch_providers, "_fetch", held_fetch)
    results: list[list] = []
    workers = [threading.Thread(target=lambda: results.append(watch_providers.all_providers())) for _ in range(8)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    assert len(asked) == 2  # one fetch: the movie and the TV list
    assert len(results) == 8 and all([p.id for p in r] == [8, 337, 350] for r in results)


def test_the_route_answers_id_name_and_logo_url(client, alice, monkeypatch):
    _lists(monkeypatch)
    _, headers = alice
    r = client.get("/streaming/providers", headers=headers)
    assert r.status_code == 200, r.text
    first = r.json()[0]
    assert first["id"] == 8
    assert first["name"] == "Netflix"
    assert first["logo_url"].endswith("/n.png") and first["logo_url"].startswith("https://")


def _ranked(provider_id: int, name: str, priority: int, *, countries: object) -> dict:
    return {
        "provider_id": provider_id,
        "provider_name": name,
        "display_priority": priority,
        "display_priorities": countries,
    }


COUNTRY_MOVIES = {
    "results": [
        _ranked(1, "Okko", 1, countries={"RU": 1}),
        _ranked(2, "Netflix", 2, countries={"ES": 5, "US": 1}),
        _ranked(3, "Movistar Plus+", 3, countries={"ES": 4, "US": True}),
        _ranked(4, "Broken ranks", 4, countries="junk"),
    ]
}
COUNTRY_SERIES = {"results": [_ranked(2, "Netflix", 9, countries={"ES": 0})]}


@pytest.mark.parametrize(
    ("query", "expected"),
    [
        ("", ["Okko", "Netflix", "Movistar Plus+", "Broken ranks"]),
        # Netflix's better Spanish rank is the series list's, though its overall priority there is worse
        ("?country=ES", ["Netflix", "Movistar Plus+", "Okko", "Broken ranks"]),
        ("?country=US", ["Netflix", "Okko", "Movistar Plus+", "Broken ranks"]),
        ("?country=RU&country=ES", ["Netflix", "Okko", "Movistar Plus+", "Broken ranks"]),
        ("?country=ZZ", ["Okko", "Netflix", "Movistar Plus+", "Broken ranks"]),
    ],
)
def test_the_readers_countries_come_first_and_nothing_is_left_out(client, alice, monkeypatch, query, expected):
    _lists(monkeypatch, COUNTRY_MOVIES, COUNTRY_SERIES)
    _, headers = alice
    r = client.get(f"/streaming/providers{query}", headers=headers)
    assert r.status_code == 200, r.text
    assert [p["name"] for p in r.json() if p["own"] is None] == expected


def test_the_other_platforms_follow_the_services_once_each(client, alice, monkeypatch):
    plex = {"results": [_ranked(538, "Plex", 1, countries={}), _ranked(8, "Netflix", 2, countries={})]}
    _lists(monkeypatch, plex, {"results": []})
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=1_000_002, name="Disc", logo_path=None))  # already used by someone's watch
        db.commit()
    finally:
        db.close()
    _, headers = alice
    rows = client.get("/streaming/providers", headers=headers).json()
    assert [(p["name"], p["own"]) for p in rows] == [
        ("Plex", "plex"),
        ("Netflix", None),
        ("TV channel", "broadcast"),
        ("Disc", "disc"),
        ("File", "file"),
        ("Pirated", "pirated"),
        ("Jellyfin", "jellyfin"),
        ("Emby", "emby"),
        ("Kodi", "kodi"),
        ("Other", "other"),
    ]


def test_one_readers_country_does_not_reorder_anothers_list(client, alice, monkeypatch):
    asked = _lists(monkeypatch, COUNTRY_MOVIES, COUNTRY_SERIES)
    _, headers = alice
    client.get("/streaming/providers?country=ES", headers=headers)
    assert client.get("/streaming/providers", headers=headers).json()[0]["name"] == "Okko"
    assert len(asked) == 2  # both from the one cached fetch


@pytest.mark.parametrize("query", ["country=es", "country=ESP", "country=", "&".join(["country=ES"] * 11)])
def test_a_malformed_country_is_refused(client, alice, monkeypatch, query):
    _lists(monkeypatch)
    _, headers = alice
    assert client.get(f"/streaming/providers?{query}", headers=headers).status_code == 422


def test_the_lists_are_kept_for_twenty_four_hours(client, alice, monkeypatch):
    asked = _lists(monkeypatch)
    clock = [1000.0]
    monkeypatch.setattr(watch_providers, "time", SimpleNamespace(monotonic=lambda: clock[0]))
    watch_providers.all_providers()
    clock[0] += watch_providers.CACHE_SECONDS - 1
    watch_providers.all_providers()
    assert len(asked) == 2  # one fetch of each list, then served from memory
    clock[0] += 2
    watch_providers.all_providers()
    assert len(asked) == 4


def test_tmdb_down_serves_the_stored_services(client, alice, monkeypatch):
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=8701, name="Stored Only", logo_path="/s.png"))
        db.commit()
    finally:
        db.close()

    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    _, headers = alice
    r = client.get("/streaming/providers", headers=headers)
    assert r.status_code == 200, r.text
    ids = [p["id"] for p in r.json()]
    assert 8701 in ids and {own.id for own in OWN_SERVICES} <= set(ids)
    assert len(ids) == len(set(ids))
    assert r.headers["X-Catalog-Partial"] == "1"  # the app asks again rather than keep this list


def test_tmdb_down_with_nothing_stored_still_lists_the_other_platforms(client, alice, monkeypatch):
    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    db = SessionLocal()
    try:
        db.query(StreamingProvider).delete()
        db.commit()
    finally:
        db.close()
    _, headers = alice
    r = client.get("/streaming/providers", headers=headers)
    assert r.status_code == 200, r.text
    assert [p["own"] for p in r.json()] == [own.mark for own in OWN_SERVICES]


def test_a_stored_own_platform_keeps_its_mark_and_is_listed_once(client, alice, monkeypatch):
    disc = next(own for own in OWN_SERVICES if own.mark == "disc")
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=disc.id, name=disc.name, logo_path=None))
        db.commit()
    finally:
        db.close()

    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    _, headers = alice
    listed = [p for p in client.get("/streaming/providers", headers=headers).json() if p["id"] == disc.id]
    assert [p["own"] for p in listed] == ["disc"]


def test_a_full_answer_is_not_marked_partial(client, alice, monkeypatch):
    _lists(monkeypatch)
    _, headers = alice
    r = client.get("/streaming/providers", headers=headers)
    assert r.status_code == 200, r.text
    assert "X-Catalog-Partial" not in r.headers


def test_the_partial_mark_is_readable_by_the_web_app(client, alice):
    _, headers = alice
    r = client.get("/streaming/providers", headers={**headers, "Origin": settings.cors_origins[0]})
    assert "x-catalog-partial" in r.headers.get("access-control-expose-headers", "").lower()


def test_signed_out_is_refused(client):
    assert client.get("/streaming/providers").status_code == 401


def test_ensure_provider_stores_a_listed_service_with_the_files_name(client, monkeypatch):
    _lists(monkeypatch)
    db = SessionLocal()
    try:
        row = watch_providers.ensure_provider(db, 337, "Disney from the file")
        db.commit()
        assert row is not None and row.name == "Disney from the file"
        assert row.logo_path == "/d.png"
        db.query(StreamingProvider).filter(StreamingProvider.id == 337).delete()
        db.commit()
    finally:
        db.close()


def test_ensure_provider_refuses_a_service_tmdb_does_not_list(client, monkeypatch):
    _lists(monkeypatch)
    db = SessionLocal()
    try:
        assert watch_providers.ensure_provider(db, 999001, "Unlisted") is None
        assert db.get(StreamingProvider, 999001) is None
    finally:
        db.close()


def test_ensure_provider_returns_a_stored_service_without_asking_tmdb(client, monkeypatch):
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=8702, name="Already There", logo_path=None))
        db.commit()
    finally:
        db.close()
    asked = _lists(monkeypatch)
    db = SessionLocal()
    try:
        assert watch_providers.ensure_provider(db, 8702, "Other name").name == "Already There"
    finally:
        db.close()
    assert asked == []


def test_ensure_provider_is_none_when_tmdb_is_down(client, monkeypatch):
    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    db = SessionLocal()
    try:
        assert watch_providers.ensure_provider(db, 999002, "Offline") is None
    finally:
        db.close()


@pytest.mark.parametrize("value", [None, "", "   "])
def test_a_missing_logo_gives_no_url(value):
    assert watch_providers.logo_url(value) is None
