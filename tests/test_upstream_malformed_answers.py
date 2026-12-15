#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 10:30:45.416987
Revised: 2026/12/15 15:49:51.248464

Upstream answers whose fields have the wrong type. A malformed TMDB, Open
Library or Wikidata value is a 502 on the route that reads it, or is skipped
on the side writes it onto our rows; it is never a 500.
"""

from datetime import date

import pytest
from _catalog_helpers import FILM, seed_title

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, MediaType, Title
from renar_backend.openlibrary import mapping, openlibrary_api
from renar_backend.routers import _catalog_map as catalog_map
from renar_backend.routers.upcoming import _history_cutoff
from renar_backend.tmdb import tmdb_episodes, tmdb_store, watch_providers
from renar_backend.upstream_fields import count_of, fits
from renar_backend.users import tvtime_import
from renar_backend.wikidata import link_titles

pytestmark = pytest.mark.regression

UNAVAILABLE = "The film catalog is unavailable"


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


def test_a_details_answer_that_is_a_list_is_a_502(client, alice, fake_tmdb):
    with SessionLocal() as db:
        film_id = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    fake_tmdb.json["/movie/603"] = ["not", "an", "object"]
    r = client.get(f"/catalog/{film_id}", headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE


def test_a_details_runtime_of_the_wrong_type_is_a_502_not_a_500(client, alice, fake_tmdb):
    with SessionLocal() as db:
        film_id = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    fake_tmdb.json["/movie/603"] = {**FILM, "runtime": "long"}
    r = client.get(f"/catalog/{film_id}", headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE


def test_malformed_detail_fields_are_skipped_when_the_title_is_synced(db):
    title = db.get(Title, seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix"))
    payload = {
        "title": "The Matrix",
        "runtime": "long",
        "release_date": 1999,
        "overview": ["not", "text"],
        "genres": "Drama",
        "external_ids": ["not", "an", "object"],
        "imdb_id": 5,
    }
    tmdb_store.store_details(db, title, payload)
    db.commit()
    assert title.runtime_minutes is None
    assert title.year is None
    assert title.overview is None
    assert title.imdb_id is None
    assert title.genre_rows == []


def test_malformed_episodes_are_skipped_and_the_rest_is_stored(db):
    title = db.get(Title, seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones"))
    data = {
        "episodes": [
            "not an episode",
            {"episode_number": "2", "name": "a string number"},
            {"episode_number": 1, "name": 5, "runtime": "x", "air_date": "2011-04-17"},
            {"episode_number": 3, "name": " Ok "},
        ]
    }
    tmdb_episodes.sync_episodes(db, title, 1, data=data)
    db.commit()
    rows = db.query(Episode).filter(Episode.title_id == title.id).order_by(Episode.episode_number).all()
    assert [(e.episode_number, e.name, e.air_date) for e in rows] == [
        (1, None, date(2011, 4, 17)),
        (3, "Ok", None),
    ]


def test_a_screen_named_with_a_date_that_is_not_text_keeps_no_year(db, fake_tmdb):
    fake_tmdb.json["/movie/603"] = {**FILM, "release_date": 1999}
    title = link_titles.screen_title(db, MediaType.film, 603)
    assert title is not None
    assert title.year is None


def test_a_search_result_with_a_name_that_is_not_text_is_refused():
    with pytest.raises(ValueError):
        catalog_map.map_results([{"id": 603, "title": 5}])


def test_a_search_result_with_an_id_that_is_not_a_whole_number_is_refused():
    with pytest.raises(ValueError):
        catalog_map.map_results([{"id": "603", "title": "The Matrix"}])


def test_a_history_cursor_after_today_is_cut_to_today():
    today = date(2026, 12, 15)
    assert _history_cutoff("2999-01-01", today) == today
    assert _history_cutoff("2026-01-01", today) == date(2026, 1, 1)


def test_a_diary_page_past_the_offset_range_is_a_422(client, alice):
    r = client.get("/diary", params={"page": 10**30}, headers=alice[1])
    assert r.status_code == 422, r.text


def test_an_open_library_author_list_that_is_not_a_list_gives_no_authors():
    doc = {"key": "/works/OL1W", "title": "A Book", "author_name": "Ann", "author_key": 5}
    assert mapping.candidate(doc)["authors"] == []


def test_an_edition_with_malformed_language_and_isbn_lists_still_maps():
    record = {"key": "/books/OL1M", "languages": 5, "isbn_10": 7, "isbn_13": "x", "publishers": "P"}
    found = openlibrary_api.edition_of(record)
    assert found is not None
    assert found["language"] is None
    assert found["isbn_10"] is None


def test_a_watch_provider_list_that_is_not_a_list_is_empty():
    assert watch_providers._entries({"results": 5}) == []


def test_a_season_episode_with_a_runtime_of_the_wrong_type_is_a_502(client, alice, fake_tmdb):
    with SessionLocal() as db:
        series_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    fake_tmdb.json["/tv/1399/season/1"] = {"episodes": [{"episode_number": 1, "runtime": "long"}]}
    r = client.get(f"/catalog/{series_id}/seasons/1", headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE


def test_malformed_show_runtime_seasons_and_next_episode_are_skipped_when_synced(db):
    title = db.get(Title, seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones"))
    payload = {
        "name": "Game of Thrones",
        "episode_run_time": [50, "long", 0, None],
        "number_of_episodes": "10",
        "number_of_seasons": 10**9,
        "next_episode_to_air": ["not", "an", "object"],
        "last_episode_to_air": "not an object",
        "status": ["Ended"],
    }
    tmdb_store.store_details(db, title, payload)
    db.commit()
    assert title.runtime_minutes == 50
    assert title.total_episodes is None
    assert title.total_seasons is None
    assert title.next_episode_season is None
    assert title.show_status is None


def test_a_stored_poster_url_longer_than_its_column_is_not_stored(db):
    title = db.get(Title, seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix"))
    tmdb_store.store_details(db, title, {"title": "The Matrix", "poster_path": "/" + "p" * 600})
    db.commit()
    assert title.poster_url is None


def test_a_work_whose_type_is_not_an_object_still_maps(fake_openlibrary):
    fake_openlibrary.json["/works/OL1W.json"] = {"type": "work", "title": "A Book"}
    fake_openlibrary.json["/search.json"] = {"docs": []}
    assert openlibrary_api.work("OL1W")["title"] == "A Book"


def test_a_search_result_whose_overview_is_not_text_is_refused():
    with pytest.raises(ValueError):
        catalog_map.map_results([{"id": 603, "title": "The Matrix", "overview": ["x"]}])


def test_a_search_result_id_beyond_the_32_bit_range_is_refused():
    with pytest.raises(ValueError):
        catalog_map.map_results([{"id": 2**31, "title": "The Matrix"}])


def test_a_count_past_its_limit_and_a_long_text_are_not_kept():
    assert count_of(10**9, 500) is None
    assert count_of(True) is None
    assert fits("x" * 21, 20) is None
    assert fits("x" * 20, 20) == "x" * 20


def test_a_screen_or_book_title_already_kept_is_found_without_asking_upstream(db, monkeypatch):
    film_id = seed_title(db, MediaType.film, tmdb_id=604, title="Kept film")
    book_id = seed_title(db, MediaType.book, openlibrary_work_id="OL45W", title="Kept book")

    def no_upstream(*args, **kwargs):
        raise AssertionError("a kept title needs no upstream call")

    monkeypatch.setattr(link_titles, "tmdb_details", no_upstream)
    monkeypatch.setattr(link_titles.openlibrary_api, "work", no_upstream)
    assert link_titles.screen_title(db, MediaType.film, 604).id == film_id
    assert link_titles.book_title(db, "OL45W").id == book_id


def test_tv_time_import_leaves_out_malformed_tmdb_results(monkeypatch):
    answers = {
        "/find/81189": {"tv_results": ["x", {"id": "7"}, {"id": 1396, "name": "Breaking Bad"}]},
        "/search/tv": {"results": [None, {"name": "no id"}, {"id": 1399, "name": "Game of Thrones"}]},
        "/search/movie": {"results": "not a list"},
    }
    monkeypatch.setattr(tvtime_import, "tmdb_get", lambda path, params=None: answers[path])
    assert tvtime_import._find_tv_by_tvdb("81189")["id"] == 1396
    assert tvtime_import._search_tv("Game of Thrones")["id"] == 1399
    assert tvtime_import._movie_search_results("Heat", None) == []


def test_tv_time_import_leaves_out_malformed_seasons_and_episodes(monkeypatch):
    show = {"seasons": ["x", {"season_number": "1"}, {"season_number": 10**6}, {"season_number": 1}]}
    season = {"episodes": [7, {"episode_number": "2", "name": ["x"]}, {"episode_number": 3, "name": "Pilot"}]}
    asked: list[str] = []

    def _tmdb_get(path, params=None):
        asked.append(path)
        return show if path == "/tv/5" else season

    monkeypatch.setattr(tvtime_import, "tmdb_get", _tmdb_get)
    assert tvtime_import._show_episode_pool(5) == [
        {"season": 1, "episode": None, "name": ""},
        {"season": 1, "episode": 3, "name": "Pilot"},
    ]
    assert asked == ["/tv/5", "/tv/5/season/1"]
