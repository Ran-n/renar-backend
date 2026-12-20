#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 14:46:56.884756
Revised: 2026/12/20 17:56:54.538792


The test-only TMDB answers (renar_backend/_test_tmdb.py, TODO 65): the fixed film and series, their Wikidata
links both ways, the fixed artwork, the request record the end-to-end tests read, and the test server's own
endpoints for it. Offline and deterministic, like test_test_upstreams.py.
"""

import httpx
import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from renar_backend import _test_tmdb, _test_upstreams
from renar_backend.tmdb import tmdb_http
from renar_backend.wikidata import adaptation_queries, wikidata_http
from renar_backend.wikidata.adaptations import screen_rows

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
DETAILS = {"append_to_response": "external_ids,credits"}


@pytest.fixture
def fixed_tmdb(monkeypatch):
    """TMDB's API and image clients answering from _test_tmdb, with an empty cache and an empty request record."""
    monkeypatch.setattr(tmdb_http, "http_client", httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)))
    monkeypatch.setattr(tmdb_http, "image_http_client", httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)))
    monkeypatch.setattr(tmdb_http, "_cache", tmdb_http.TTLCache(ttl_seconds=60, max_entries=64))
    monkeypatch.setattr(tmdb_http.settings, "tmdb_api_key", "itest-fake-tmdb-key-0123456789")
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    _test_tmdb.REQUESTS.clear()
    yield
    _test_tmdb.REQUESTS.clear()


@pytest.fixture
def fixed_wikidata(monkeypatch):
    """Wikidata's query client answering from _test_upstreams (which routes its SPARQL to _test_wikidata)."""
    monkeypatch.setattr(
        wikidata_http, "http_client", httpx.Client(transport=httpx.MockTransport(_test_upstreams.handle))
    )
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    monkeypatch.setattr(wikidata_http, "_cache", wikidata_http.TTLCache(ttl_seconds=60, max_entries=64))


def test_the_film_details_carry_its_title_and_wikidata_id(fixed_tmdb):
    data = tmdb_http.tmdb_get("/movie/900101", DETAILS)
    assert data["title"] == "Pride & Prejudice (fixture film)"
    assert data["release_date"] == "2005-09-16"
    assert data["runtime"] == 127
    assert data["external_ids"]["wikidata_id"] == "Q900101"


def test_the_series_details_carry_its_name_and_seasons(fixed_tmdb):
    data = tmdb_http.tmdb_get("/tv/900301", DETAILS)
    assert data["name"] == "Pride and Prejudice (fixture series)"
    assert data["first_air_date"] == "1995-09-24"
    assert data["number_of_seasons"] == 1


def test_external_ids_answer_on_their_own_path(fixed_tmdb):
    assert tmdb_http.tmdb_get("/movie/900101/external_ids") == {
        "imdb_id": "tt9000101",
        "wikidata_id": "Q900101",
        "tvdb_id": None,
    }


def test_an_unknown_id_is_not_found(fixed_tmdb):
    from fastapi import HTTPException

    with pytest.raises(HTTPException) as caught:
        tmdb_http.tmdb_get("/movie/123456789")
    assert caught.value.status_code == 404


def test_a_path_the_fake_does_not_know_is_not_found(fixed_tmdb):
    response = _test_tmdb.handle(httpx.Request("GET", "https://api.themoviedb.org/3/person/1"))
    assert response.status_code == 404


def test_search_finds_the_fixed_film_by_its_title(fixed_tmdb):
    results = tmdb_http.tmdb_get("/search/movie", {"query": "pride"})["results"]
    assert [r["id"] for r in results] == [900101]
    assert results[0]["title"] == "Pride & Prejudice (fixture film)"


def test_search_for_nothing_finds_nothing(fixed_tmdb):
    assert tmdb_http.tmdb_get("/search/tv", {"query": "zzz no such series"})["results"] == []


def test_trending_and_popular_lists_offer_the_fixed_screens(fixed_tmdb):
    movies = tmdb_http.tmdb_get("/trending/movie/week")["results"]
    series = tmdb_http.tmdb_get("/tv/popular")["results"]
    assert [m["id"] for m in movies] == [900101]
    assert [s["id"] for s in series] == [900301]


def test_the_artwork_of_a_screen_is_a_png(fixed_tmdb):
    response = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)).get(
        "https://image.tmdb.org/t/p/w500/pride-film.png"
    )
    assert response.status_code == 200
    assert response.content.startswith(PNG_MAGIC)


def test_artwork_that_is_not_fixed_is_not_found(fixed_tmdb):
    response = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)).get(
        "https://image.tmdb.org/t/p/w500/fixture/unknown.png"
    )
    assert response.status_code == 404


def test_every_path_answered_is_recorded_for_the_end_to_end_tests(fixed_tmdb):
    tmdb_http.tmdb_get("/movie/900101", DETAILS)
    tmdb_http.tmdb_get("/search/tv", {"query": "pride"})
    assert _test_tmdb.REQUESTS == ["/3/movie/900101", "/3/search/tv"]


def test_a_screen_links_to_its_fixed_book(fixed_wikidata):
    rows = wikidata_http.sparql(adaptation_queries.books_of_screen_query("Q900101"))
    assert rows == [{"work": "OL100W", "match": "direct"}]


def test_a_book_links_to_its_fixed_screens(fixed_wikidata):
    rows = wikidata_http.sparql(adaptation_queries.screens_of_book_query("OL100W"))
    assert screen_rows(rows) == [("film", 900101, "direct"), ("tv_show", 900301, "direct")]


def test_a_book_with_no_screens_has_no_links(fixed_wikidata):
    assert wikidata_http.sparql(adaptation_queries.screens_of_book_query("OL300W")) == []


def test_a_screen_with_no_book_has_no_links(fixed_wikidata):
    assert wikidata_http.sparql(adaptation_queries.books_of_screen_query("Q1")) == []


def test_the_test_server_endpoints_read_and_clear_the_record(fixed_tmdb):
    app = FastAPI()
    _test_tmdb.register_routes(app)
    client = TestClient(app)
    tmdb_http.tmdb_get("/movie/900101")
    assert client.get("/_itest/tmdb_requests").json() == {"paths": ["/3/movie/900101"]}
    assert client.post("/_itest/tmdb_requests/clear").json() == {"ok": True}
    assert client.get("/_itest/tmdb_requests").json() == {"paths": []}


LARKHOLLOW = 900302


def _season(number: int) -> dict:
    return tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}/season/{number}")


def test_the_fictional_series_details_carry_its_seasons_and_last_episode(fixed_tmdb):
    data = tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}", DETAILS)
    assert data["name"] == "Larkhollow (fixture series)"
    assert data["number_of_seasons"] == 2
    assert data["number_of_episodes"] == 18
    assert [s["season_number"] for s in data["seasons"]] == [1, 2]
    assert [s["episode_count"] for s in data["seasons"]] == [10, 8]
    assert data["last_episode_to_air"]["season_number"] == 2
    assert data["last_episode_to_air"]["episode_number"] == 8
    assert data["external_ids"]["wikidata_id"] == "Q900302"


def test_the_fictional_series_has_an_invented_cast_and_a_director(fixed_tmdb):
    credits = tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}", DETAILS)["credits"]
    assert [c["name"] for c in credits["cast"]] == ["Fixture Actor One", "Fixture Actor Two", "Fixture Actor Three"]
    assert [c["job"] for c in credits["crew"]] == ["Director"]


def test_the_credits_path_answers_on_its_own_before_any_details_call(fixed_tmdb):
    # TMDB serves /tv/{id}/credits by itself, and a title page asks for it in parallel with the details: a cold
    # title must not 404 on it.
    data = tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}/credits", {})
    assert data["id"] == LARKHOLLOW
    assert [c["name"] for c in data["cast"]] == ["Fixture Actor One", "Fixture Actor Two", "Fixture Actor Three"]
    assert [c["job"] for c in data["crew"]] == ["Director"]


def test_each_season_lists_its_episodes_in_order_with_their_stills(fixed_tmdb):
    for number, size in ((1, 10), (2, 8)):
        episodes = _season(number)["episodes"]
        assert [e["episode_number"] for e in episodes] == list(range(1, size + 1))
        assert {e["season_number"] for e in episodes} == {number}
        assert all(e["still_path"] == f"/larkhollow-s{number}e{e['episode_number']}.png" for e in episodes)
        assert all(e["runtime"] == 44 for e in episodes)


def test_episode_air_dates_are_in_the_past_and_in_order(fixed_tmdb):
    dates = [e["air_date"] for e in _season(1)["episodes"]] + [e["air_date"] for e in _season(2)["episodes"]]
    assert dates == sorted(dates)
    assert dates[-1] < "2003-01-01"


def test_a_season_the_series_does_not_have_is_not_found(fixed_tmdb):
    from fastapi import HTTPException

    with pytest.raises(HTTPException) as caught:
        tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}/season/3")
    assert caught.value.status_code == 404


def test_an_episode_of_a_season_the_series_does_not_have_is_not_found(fixed_tmdb):
    response = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)).get(
        f"https://api.themoviedb.org/3/tv/{LARKHOLLOW}/season/2/episode/9/images"
    )
    assert response.status_code == 404


def test_an_episode_offers_two_alternate_stills(fixed_tmdb):
    stills = tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}/season/1/episode/3/images")["stills"]
    assert [s["file_path"] for s in stills] == ["/larkhollow-s1e3-alt.png", "/larkhollow-s1e3-alt2.png"]


def test_the_stills_and_alternates_are_pngs_from_the_image_route(fixed_tmdb):
    client = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle))
    for path in ("/larkhollow-s2e8.png", "/larkhollow-s1e1-alt2.png", "/larkhollow-poster-3.png"):
        response = client.get(f"https://image.tmdb.org/t/p/w500{path}")
        assert response.status_code == 200, path
        assert response.content.startswith(PNG_MAGIC), path


def test_a_still_the_series_does_not_have_is_not_found(fixed_tmdb):
    response = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)).get(
        "https://image.tmdb.org/t/p/w500/larkhollow-s3e1.png"
    )
    assert response.status_code == 404


def test_the_series_offers_alternate_posters_and_backdrops(fixed_tmdb):
    images = tmdb_http.tmdb_get(f"/tv/{LARKHOLLOW}/images")
    assert len(images["posters"]) == 3
    assert len(images["backdrops"]) == 2
    assert images["posters"][0]["file_path"] == "/larkhollow.png"


def test_search_finds_the_fictional_series_by_its_name(fixed_tmdb):
    results = tmdb_http.tmdb_get("/search/tv", {"query": "larkhollow"})["results"]
    assert [r["id"] for r in results] == [LARKHOLLOW]
    assert results[0]["name"] == "Larkhollow (fixture series)"


def test_the_fictional_series_is_not_in_the_trending_or_popular_lists(fixed_tmdb):
    assert LARKHOLLOW not in [s["id"] for s in tmdb_http.tmdb_get("/tv/popular")["results"]]
    assert LARKHOLLOW not in [s["id"] for s in tmdb_http.tmdb_get("/trending/tv/week")["results"]]


def test_the_watch_provider_lists_offer_three_invented_services(fixed_tmdb):
    movie = tmdb_http.tmdb_get("/watch/providers/movie")["results"]
    series_list = tmdb_http.tmdb_get("/watch/providers/tv")["results"]
    assert movie == series_list
    assert [p["provider_name"] for p in movie[:3]] == ["Fixture Stream", "Fixture Cinema Pass", "Fixture Video Hub"]
    assert [p["provider_id"] for p in movie[:3]] == [9001, 9002, 9003]
    assert len({p["provider_id"] for p in movie}) == len(movie)


def test_a_service_logo_is_a_png_from_the_image_route(fixed_tmdb):
    response = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle)).get(
        "https://image.tmdb.org/t/p/w92/fixture-stream-logo.png"
    )
    assert response.status_code == 200
    assert response.content.startswith(PNG_MAGIC)


def test_the_fixed_film_offers_alternate_posters_and_backdrops(fixed_tmdb):
    images = tmdb_http.tmdb_get("/movie/900101/images")
    assert [p["file_path"] for p in images["posters"]] == [
        "/pride-film.png",
        "/pride-film-alt.png",
        "/pride-film-alt2.png",
    ]
    assert [b["file_path"] for b in images["backdrops"]] == ["/pride-film-backdrop.png", "/pride-film-backdrop-alt.png"]


def test_the_fixed_film_alternates_are_pngs_from_the_image_route(fixed_tmdb):
    client = httpx.Client(transport=httpx.MockTransport(_test_tmdb.handle))
    response = client.get("https://image.tmdb.org/t/p/w500/pride-film-alt2.png")
    assert response.status_code == 200
    assert response.content.startswith(PNG_MAGIC)
