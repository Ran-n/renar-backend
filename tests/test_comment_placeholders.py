#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:36:18.317699
Revised: 2026/12/23 12:36:18.317699

Deleting an account never deletes somebody else's reply (social/comment_placeholders.py):
the account's comments stay as empty placeholders while others' replies hang from them,
and go with the last of those replies, whoever deletes it. Also what a placeholder shows
in GET /comments and refuses (reactions, reports, replies, moderation).
"""

import pytest
from conftest import hard_delete, login, register
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.models import Comment, CommentLike, CommentReport, MediaType, Title
from renar_backend.social import comment_placeholders

pytestmark = pytest.mark.regression


@pytest.fixture
def people(client, alice) -> dict[str, int]:
    return {"alice": alice[0]["id"], **{name: register(client, name)["id"] for name in ("bob", "carol")}}


def _write(people: dict, *rows: tuple[str, str, str | None]) -> dict[str, int]:
    """Comments on one film, each (name, author, the name it answers)."""
    ids: dict[str, int] = {}
    with SessionLocal() as db:
        title = Title(media_type=MediaType.film, tmdb_id=949, title="Heat")
        db.add(title)
        db.flush()
        for name, author, parent in rows:
            comment = Comment(
                user_id=people[author],
                text=name,
                parent_id=ids.get(parent),
                title_id=None if parent else title.id,
            )
            db.add(comment)
            db.flush()
            ids[name] = comment.id
        db.commit()
    return ids


def _left(ids: dict[str, int]) -> dict[str, tuple[int | None, str]]:
    """The comments still there, by name: their author and text."""
    names = {comment_id: name for name, comment_id in ids.items()}
    with SessionLocal() as db:
        return {names[c.id]: (c.user_id, c.text) for c in db.query(Comment)}


def _count(model) -> int:
    with SessionLocal() as db:
        return db.query(model).count()


_CHAIN = (
    ("root", "alice", None),
    ("bob_reply", "bob", "root"),
    ("alice_reply", "alice", "bob_reply"),
    ("deepest", "bob", "alice_reply"),
    ("alice_end", "alice", "deepest"),
    ("alice_side", "alice", "root"),
)


def _react(ids: dict[str, int], people: dict[str, int]) -> None:
    with SessionLocal() as db:
        db.add(CommentLike(comment_id=ids["root"], user_id=people["bob"], value=1))
        db.add(CommentLike(comment_id=ids["bob_reply"], user_id=people["carol"], value=1))
        db.add(CommentReport(comment_id=ids["alice_reply"], user_id=people["bob"], reason="spam"))
        db.add(CommentReport(comment_id=ids["deepest"], user_id=people["carol"], reason="spam"))
        db.commit()


@pytest.mark.parametrize("batch", [1, 500])
def test_other_peoples_replies_stay_under_placeholders(people, monkeypatch, batch):
    monkeypatch.setattr(comment_placeholders, "_BATCH", batch)
    ids = _write(people, *_CHAIN)
    _react(ids, people)

    hard_delete(people["alice"])

    bob = people["bob"]
    assert _left(ids) == {
        "root": (None, ""),
        "bob_reply": (bob, "bob_reply"),
        "alice_reply": (None, ""),
        "deepest": (bob, "deepest"),
    }
    # what others said about bob's replies stays; what was about alice's comments went with them
    assert (_count(CommentLike), _count(CommentReport)) == (1, 1)


def test_a_thread_of_only_the_accounts_own_comments_goes_whole(people, monkeypatch):
    """One row per statement: the leaves-first order alone keeps every parent key whole."""
    monkeypatch.setattr(comment_placeholders, "_BATCH", 1)
    ids = _write(people, ("root", "alice", None), ("a", "alice", "root"), ("b", "alice", "a"), ("c", "alice", "root"))
    hard_delete(people["alice"])
    assert _left(ids) == {}


def test_placeholders_go_when_the_last_account_that_replied_goes(people):
    ids = _write(people, *_CHAIN)
    hard_delete(people["alice"])
    hard_delete(people["bob"])
    assert _left(ids) == {}


def test_a_reply_to_a_kept_reply_keeps_the_whole_way_up(people):
    ids = _write(people, *_CHAIN, ("carol_end", "carol", "alice_end"))
    hard_delete(people["alice"])
    hard_delete(people["bob"])
    left = _left(ids)
    assert left.pop("carol_end") == (people["carol"], "carol_end")
    assert set(left) == {"root", "bob_reply", "alice_reply", "deepest", "alice_end"}
    assert set(left.values()) == {(None, "")}


def test_deleting_the_last_reply_takes_the_placeholders_above_it(client, people):
    ids = _write(people, *_CHAIN)
    hard_delete(people["alice"])
    bob = login(client, "bob")

    assert client.delete(f"/comments/{ids['deepest']}", headers=bob).status_code == 204
    assert set(_left(ids)) == {"root", "bob_reply"}
    assert client.delete(f"/comments/{ids['bob_reply']}", headers=bob).status_code == 204
    assert _left(ids) == {}


def test_a_placeholder_stays_while_another_reply_hangs_from_it(client, people):
    ids = _write(people, ("root", "alice", None), ("one", "bob", "root"), ("two", "carol", "root"))
    hard_delete(people["alice"])
    client.delete(f"/comments/{ids['one']}", headers=login(client, "bob"))
    assert set(_left(ids)) == {"root", "two"}


def test_a_comment_under_a_living_one_leaves_its_parent_alone(client, people):
    ids = _write(people, ("root", "alice", None), ("one", "bob", "root"))
    client.delete(f"/comments/{ids['one']}", headers=login(client, "bob"))
    assert set(_left(ids)) == {"root"}


def _thread(client, name: str) -> list[dict]:
    with SessionLocal() as db:
        title_id = db.query(Title.id).scalar()
    r = client.get("/comments", params={"title_id": title_id}, headers=login(client, name))
    assert r.status_code == 200, r.text
    return r.json()


def test_a_thread_shows_the_placeholder_with_its_replies(client, people):
    ids = _write(people, *_CHAIN)
    hard_delete(people["alice"])

    [root] = _thread(client, "carol")

    assert (root["id"], root["user_id"], root["username"], root["text"]) == (ids["root"], None, None, "")
    assert (root["mine"], root["likes"], root["avatar"], root["badge"]) == (False, 0, None, None)
    [reply] = root["replies"]
    assert (reply["username"], reply["text"]) == ("bob", "bob_reply")
    assert reply["replies"][0]["user_id"] is None


def test_a_block_still_hides_the_blocked_reply_under_a_placeholder(client, people):
    _write(people, ("root", "alice", None), ("one", "bob", "root"), ("two", "carol", "root"))
    hard_delete(people["alice"])
    assert client.post(f"/users/{people['bob']}/block", headers=login(client, "carol")).status_code < 300
    [root] = _thread(client, "carol")
    assert [reply["username"] for reply in root["replies"]] == ["carol"]


@pytest.mark.parametrize("action", ["like", "dislike", "report"])
def test_nobody_reacts_to_or_reports_a_placeholder(client, people, action):
    ids = _write(people, ("root", "alice", None), ("one", "bob", "root"))
    hard_delete(people["alice"])
    r = client.post(f"/comments/{ids['root']}/{action}", headers=login(client, "carol"))
    assert r.status_code == 404


def test_nobody_replies_to_or_deletes_a_placeholder(client, people):
    ids = _write(people, ("root", "alice", None), ("one", "bob", "root"))
    hard_delete(people["alice"])
    carol = login(client, "carol")
    with SessionLocal() as db:
        title_id = db.query(Title.id).scalar()
    body = {"title_id": title_id, "media_type": "film", "text": "hi", "parent_id": ids["root"]}
    r = client.post("/comments", json=body, headers=carol)
    assert (r.status_code, r.json()["detail"]) == (404, "Parent comment not found")
    assert client.delete(f"/comments/{ids['root']}", headers=carol).status_code == 404


def test_the_admin_page_lists_no_placeholder_and_a_removal_prunes_it(client, people, admin_enabled):
    ids = _write(people, *_CHAIN)
    hard_delete(people["alice"])
    page = client.get("/admin/comments", headers=admin_enabled)
    assert page.status_code == 200 and "deepest" in page.text

    form = {"reason": "spam", "details": ""}
    refused = client.post(f"/admin/comments/{ids['root']}/delete", data=form, headers=admin_enabled)
    assert refused.status_code == 404
    # bob_reply goes with the placeholder and the reply beneath it; the root had nothing else
    done = client.post(f"/admin/comments/{ids['bob_reply']}/delete", data=form, headers=admin_enabled)
    assert done.status_code < 400, done.text
    assert _left(ids) == {}


def test_a_placeholder_can_hold_no_text(people):
    ids = _write(people, ("root", "alice", None))
    with SessionLocal() as db:
        db.get(Comment, ids["root"]).user_id = None
        with pytest.raises(IntegrityError, match="ck_comments_placeholder_empty"):
            db.commit()
