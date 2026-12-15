#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.753897
Revised: 2026/12/14 03:35:48.560543

Pages that used to load everything they held: a comment thread's replies (capped per page,
the oldest kept so a kept reply's parent is always kept), the users a reader blocked and
the lists a reader owns (paged, `limit` 60 by default as the follow lists are), and a list's
item count (counted, not loaded).
"""

import pytest
from _catalog_helpers import catalog_title_id
from _query_count import recorded_queries

from renar_backend.social import comment_threads

pytestmark = pytest.mark.regression


def _heat() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")}


def _comment(client, headers, text: str, *, parent_id: int | None = None) -> dict:
    body = {**_heat(), "text": text}
    if parent_id is not None:
        body["parent_id"] = parent_id
    r = client.post("/comments", json=body, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _thread(client, headers) -> list[dict]:
    r = client.get("/comments", params=_heat(), headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def test_a_thread_page_keeps_the_oldest_replies_up_to_the_cap(client, alice, monkeypatch):
    """Regression: every reply of a page's roots was loaded, however many there were."""
    _, headers = alice
    monkeypatch.setattr(comment_threads, "THREAD_REPLY_CAP", 2)
    root = _comment(client, headers, "The root")
    for number in range(1, 5):
        _comment(client, headers, f"reply {number}", parent_id=root["id"])

    (listed,) = _thread(client, headers)

    assert [reply["text"] for reply in listed["replies"]] == ["reply 1", "reply 2"]


def test_a_thread_under_the_cap_shows_every_reply(client, alice):
    _, headers = alice
    root = _comment(client, headers, "The root")
    for number in range(1, 4):
        _comment(client, headers, f"reply {number}", parent_id=root["id"])

    (listed,) = _thread(client, headers)

    assert [reply["text"] for reply in listed["replies"]] == ["reply 1", "reply 2", "reply 3"]


def test_the_blocked_users_are_paged_newest_block_first(client, alice, bob, make_user):
    _, headers = alice
    carol, _ = make_user("carol")
    dave, _ = make_user("dave")
    for user in (bob[0], carol, dave):
        assert client.post(f"/users/{user['id']}/block", headers=headers).status_code == 204

    everyone = client.get("/users/blocked", headers=headers).json()
    assert [u["username"] for u in everyone] == ["dave", "carol", "bob"]
    page = client.get("/users/blocked", params={"limit": 2, "offset": 1}, headers=headers).json()
    assert [u["username"] for u in page] == ["carol", "bob"]


def test_lists_are_paged_newest_first(client, alice):
    _, headers = alice
    for name in ("first", "second", "third"):
        assert client.post("/lists", json={"name": name}, headers=headers).status_code == 201

    page = client.get("/lists", params={"limit": 2}, headers=headers).json()
    assert [lst["name"] for lst in page] == ["third", "second"]
    rest = client.get("/lists", params={"limit": 2, "offset": 2}, headers=headers).json()
    assert [lst["name"] for lst in rest] == ["first"]
    assert [lst["name"] for lst in client.get("/lists", headers=headers).json()] == ["third", "second", "first"]


def test_renaming_a_list_reports_its_item_count(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Films"}, headers=headers).json()
    for title_id in (catalog_title_id("film", 1, "One"), catalog_title_id("film", 2, "Two")):
        r = client.post(f"/lists/{lst['id']}/items", json={"media_type": "film", "title_id": title_id}, headers=headers)
        assert r.status_code == 201, r.text

    with recorded_queries() as statements:
        r = client.patch(f"/lists/{lst['id']}", json={"name": "Renamed"}, headers=headers)

    assert (r.status_code, r.json()["item_count"]) == (200, 2)
    # Regression: the count came from loading every item of the list (`len(lst.items)`).
    assert not any("list_items.position" in s for s in statements)
