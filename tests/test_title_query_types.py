#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.610878
Revised: 2026/12/14 03:35:38.610878

A title named by its id with a media type the title isn't of: the writes answer 422 ("That
title is of another media type"), and so do the reads that name a title the same way (the
ratings, the comments, the reviews). Regression: the reads returned the other type's data.
"""

import pytest
from _catalog_helpers import catalog_title_id

pytestmark = pytest.mark.regression

WRONG_TYPE = "That title is of another media type"


@pytest.fixture
def film_id() -> int:
    return catalog_title_id("film", 949, "Heat")


@pytest.mark.parametrize(
    ("path", "params"),
    [
        ("/media/ratings", {}),
        ("/comments", {"sort": "desc"}),
        ("/media/reviews", {}),
    ],
)
def test_a_read_of_a_film_asked_as_a_show_is_422(client, alice, film_id, path, params):
    _, headers = alice
    r = client.get(path, params={"title_id": film_id, "media_type": "tv_show", **params}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, WRONG_TYPE)


@pytest.mark.parametrize("path", ["/media/ratings", "/comments", "/media/reviews"])
def test_a_read_with_the_right_type_answers(client, alice, film_id, path):
    _, headers = alice
    r = client.get(path, params={"title_id": film_id, "media_type": "film"}, headers=headers)
    assert r.status_code == 200, r.text


@pytest.mark.parametrize("path", ["/media/ratings", "/comments", "/media/reviews"])
def test_a_read_naming_only_the_id_is_not_type_checked(client, alice, film_id, path):
    _, headers = alice
    r = client.get(path, params={"title_id": film_id}, headers=headers)
    assert r.status_code == 200, r.text
