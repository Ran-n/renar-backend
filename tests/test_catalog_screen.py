#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.325089
Revised: 2026/12/10 22:01:36.949090

The screen side of the catalog (item 85): a film's or series' credits (every
person named by Renar person id, photos on /images/people/), a series' seasons,
and the alternate posters, backdrops and stills a custom picture is picked
from (each named by artwork id). A book has none of these: 422.
"""

import pytest
from _catalog_helpers import CREDITS, IMAGES_BACKDROPS, IMAGES_POSTERS, IMAGES_STILLS, SEASON, seed_title

from renar_backend.database import SessionLocal
from renar_backend.image_urls import artwork_id_for
from renar_backend.models import MediaType, Person

pytestmark = pytest.mark.regression


def _film(db) -> int:
    return seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")


def _series(db) -> int:
    return seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")


def test_a_film_credits_name_people_by_renar_id(client, alice, fake_tmdb):
    fake_tmdb.json["/movie/603/credits"] = CREDITS
    with SessionLocal() as db:
        title_id = _film(db)
    r = client.get(f"/catalog/{title_id}/credits", headers=alice[1])
    assert r.status_code == 200, r.text
    body = r.json()
    keanu, no_photo = body["cast"]
    assert (keanu["name"], keanu["character"]) == ("Keanu Reeves", "Neo")
    assert keanu["profile_url"] == f"/images/people/{keanu['id']}?size=w185"
    assert no_photo["profile_url"] is None
    assert [d["name"] for d in body["directors"]] == ["Lana Wachowski"]
    assert body["director_role"] == "Directed by"
    [editor] = body["crew"]  # the director is not repeated among the crew
    assert (editor["character"], editor["department"]) == ("Editor", "Editing")
    assert editor["profile_url"] == f"/images/people/{editor['id']}?size=w185"
    assert "101" not in r.text.replace(str(keanu["id"]), "")  # no TMDB person id leaves the backend
    with SessionLocal() as db:
        assert db.get(Person, keanu["id"]).tmdb_id == 101


def test_a_series_credits_name_its_creators(client, alice, fake_tmdb):
    fake_tmdb.json["/tv/1399/credits"] = CREDITS
    fake_tmdb.record_show()
    with SessionLocal() as db:
        title_id = _series(db)
    body = client.get(f"/catalog/{title_id}/credits", headers=alice[1]).json()
    assert body["director_role"] == "Created by"
    assert [d["name"] for d in body["directors"]] == ["David Benioff"]


def test_a_credits_person_is_the_same_row_every_time(client, alice, fake_tmdb):
    fake_tmdb.json["/movie/603/credits"] = CREDITS
    with SessionLocal() as db:
        title_id = _film(db)
    first = client.get(f"/catalog/{title_id}/credits", headers=alice[1]).json()
    second = client.get(f"/catalog/{title_id}/credits", headers=alice[1]).json()
    assert first["cast"][0]["id"] == second["cast"][0]["id"]


def test_credits_of_a_book_are_422(client, alice, fake_openlibrary):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="A Book")
    r = client.get(f"/catalog/{title_id}/credits", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (422, "A book has no credits")


def test_a_series_season_lists_its_episodes_with_stills_and_guests(client, alice, fake_tmdb):
    fake_tmdb.json["/tv/1399/season/1"] = SEASON
    with SessionLocal() as db:
        title_id = _series(db)
    r = client.get(f"/catalog/{title_id}/seasons/1", params={"language": "en"}, headers=alice[1])
    assert r.status_code == 200, r.text
    first, second = r.json()
    assert (first["season"], first["episode"], first["name"], first["runtime"]) == (1, 1, "Winter Is Coming", 62)
    assert first["still_url"] == f"/images/titles/{title_id}/seasons/1/episodes/1/still?size=w300"
    assert second["still_url"] is None and second["name"] == "The Kingsroad"
    [guest] = first["guest_stars"]
    assert (guest["name"], guest["character"]) == ("Guest Star", "Guest")
    assert guest["profile_url"] == f"/images/people/{guest['id']}?size=w185"


def test_a_film_has_no_seasons(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = _film(db)
    r = client.get(f"/catalog/{title_id}/seasons/1", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (422, "Only a series has seasons")


def test_a_season_of_a_book_is_422(client, alice, fake_openlibrary):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="A Book")
    assert client.get(f"/catalog/{title_id}/seasons/1", headers=alice[1]).status_code == 422


def test_artwork_posters_and_backdrops_name_each_picture_by_artwork_id(client, alice, fake_tmdb):
    fake_tmdb.json["/movie/603/images"] = IMAGES_POSTERS | IMAGES_BACKDROPS
    with SessionLocal() as db:
        title_id = _film(db)
    [poster] = client.get(f"/catalog/{title_id}/artwork", headers=alice[1]).json()
    artwork = artwork_id_for("/alt1.jpg")
    assert poster == {
        "artwork_id": artwork,
        "preview_url": f"/images/artwork/{artwork}?size=w185",
        "url": f"/images/artwork/{artwork}?size=w500",
    }
    [backdrop] = client.get(f"/catalog/{title_id}/artwork", params={"kind": "backdrop"}, headers=alice[1]).json()
    artwork = artwork_id_for("/bg1.jpg")
    assert backdrop["url"] == f"/images/artwork/{artwork}?size=w780"
    assert backdrop["preview_url"] == f"/images/artwork/{artwork}?size=w300"


def test_an_artwork_kind_outside_the_list_is_422(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = _film(db)
    assert client.get(f"/catalog/{title_id}/artwork", params={"kind": "banner"}, headers=alice[1]).status_code == 422


def test_artwork_of_a_book_is_422(client, alice, fake_openlibrary):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="A Book")
    assert client.get(f"/catalog/{title_id}/artwork", headers=alice[1]).status_code == 422


def test_episode_stills_are_named_by_artwork_id(client, alice, fake_tmdb):
    fake_tmdb.json["/tv/1399/season/1/episode/1/images"] = IMAGES_STILLS
    with SessionLocal() as db:
        title_id = _series(db)
    [still] = client.get(f"/catalog/{title_id}/seasons/1/episodes/1/stills", headers=alice[1]).json()
    artwork = artwork_id_for("/st1.jpg")
    assert still == {
        "artwork_id": artwork,
        "preview_url": f"/images/artwork/{artwork}?size=w300",
        "url": f"/images/artwork/{artwork}?size=original",
    }


def test_stills_of_a_film_are_422(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = _film(db)
    r = client.get(f"/catalog/{title_id}/seasons/1/episodes/1/stills", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (422, "Only a series has stills")


def test_a_screen_route_for_a_title_with_no_catalog_entry_is_404(client, alice):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.film, title="Made Up")
    assert client.get(f"/catalog/{title_id}/credits", headers=alice[1]).status_code == 404
