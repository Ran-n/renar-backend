#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:37:25.238186
Revised: 2026/12/10 22:01:37.352058

Comments, reviews and list items refuse a title id whose title has another
media type than the request's, with the same 422 POST /media answers.
"""

import pytest
from _catalog_helpers import catalog_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import ReviewWhitelist

pytestmark = pytest.mark.regression

WRONG_KIND = "That title is of another media type"


def _film_id() -> int:
    return catalog_title_id("film", 949, "Heat")


def test_comment_on_a_title_of_another_kind_is_refused(client, alice):
    _, headers = alice
    payload = {"media_type": "tv_show", "title_id": _film_id(), "text": "Wrong kind."}
    r = client.post("/comments", json=payload, headers=headers)
    assert r.status_code == 422
    assert r.json()["detail"] == WRONG_KIND


def test_review_of_a_title_of_another_kind_is_refused(client, alice):
    user, headers = alice
    db = SessionLocal()
    try:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    finally:
        db.close()
    params = {"media_type": "tv_show", "title_id": _film_id()}
    r = client.post("/media/reviews", params=params, json={"text": "Wrong kind.", "rating": 50}, headers=headers)
    assert r.status_code == 422
    assert r.json()["detail"] == WRONG_KIND


def test_list_item_of_a_title_of_another_kind_is_refused(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Mixed"}, headers=headers).json()
    payload = {"media_type": "tv_show", "title_id": _film_id()}
    r = client.post(f"/lists/{lst['id']}/items", json=payload, headers=headers)
    assert r.status_code == 422
    assert r.json()["detail"] == WRONG_KIND


def test_list_item_of_the_same_kind_is_accepted(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Films"}, headers=headers).json()
    payload = {"media_type": "film", "title_id": _film_id()}
    r = client.post(f"/lists/{lst['id']}/items", json=payload, headers=headers)
    assert r.status_code == 201, r.text
