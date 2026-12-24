#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/15 00:21:52.614876
Revised: 2026/12/24 20:21:41.504271

Blocking users: block/unblock/list, and everything a block hides, both ways
(profile, library, follow, search, follower lists, comments with their reply
subtree, reviews), plus cleanup on account deletion and the GDPR export.
"""

import io
import json
import logging
import threading

import py7zr
import pytest
from _catalog_helpers import catalog_title_id
from _race_helpers import unique_violation
from _waits import PATIENCE_S
from conftest import hard_delete
from sqlalchemy import text

from renar_backend.database import SessionLocal
from renar_backend.models import Follow, MediaType, ReviewWhitelist, User, UserBlock
from renar_backend.social import blocks
from renar_backend.users.export import build_export


def _film() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id(MediaType.film, 949, "Heat")}


@pytest.fixture
def carol(make_user):
    return make_user("carol")


def _block(client, headers, user_id: int) -> None:
    assert client.post(f"/users/{user_id}/block", headers=headers).status_code == 204


def _comment(client, headers, text: str = "A classic.", *, parent_id: int | None = None) -> dict:
    payload = {**_film(), "text": text}
    if parent_id is not None:
        payload["parent_id"] = parent_id
    r = client.post("/comments", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _comments(client, headers) -> list[dict]:
    return client.get("/comments", params=_film(), headers=headers).json()


def _review(client, user: dict, headers) -> dict:
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    r = client.post(
        "/media/reviews",
        params=_film(),
        json={"text": "A genuine masterpiece.", "rating": 95},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    return r.json()


def _block_rows() -> list[tuple[int, int]]:
    with SessionLocal() as db:
        return [(b.blocker_id, b.blocked_id) for b in db.query(UserBlock).all()]


# ---------- block / unblock / list ----------


def test_block_list_unblock_roundtrip(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    assert client.get("/users/blocked", headers=headers).json() == []

    _block(client, headers, bob_user["id"])
    blocked = client.get("/users/blocked", headers=headers).json()
    assert [u["username"] for u in blocked] == ["bob"]
    assert "email" not in blocked[0]

    assert client.delete(f"/users/{bob_user['id']}/block", headers=headers).status_code == 204
    assert client.get("/users/blocked", headers=headers).json() == []


def test_blocked_list_is_newest_first_and_only_my_own_blocks(client, alice, bob, carol):
    _, headers = alice
    bob_user, bob_headers = bob
    carol_user, _ = carol
    _block(client, headers, bob_user["id"])
    _block(client, headers, carol_user["id"])
    assert [u["username"] for u in client.get("/users/blocked", headers=headers).json()] == ["carol", "bob"]
    # being blocked doesn't put the blocker in my list: only the blocker may undo it
    assert client.get("/users/blocked", headers=bob_headers).json() == []


def test_blocked_route_is_not_read_as_a_user_id(client, alice):
    """`/users/blocked` must be matched before `/users/{user_id}` (422 otherwise)."""
    _, headers = alice
    assert client.get("/users/blocked", headers=headers).status_code == 200


def test_block_requires_auth(client, alice):
    user, _ = alice
    assert client.post(f"/users/{user['id']}/block").status_code == 401
    assert client.delete(f"/users/{user['id']}/block").status_code == 401
    assert client.get("/users/blocked").status_code == 401


def test_block_and_unblock_are_idempotent(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    _block(client, headers, bob_user["id"])
    _block(client, headers, bob_user["id"])
    assert len(_block_rows()) == 1
    assert client.delete(f"/users/{bob_user['id']}/block", headers=headers).status_code == 204
    assert client.delete(f"/users/{bob_user['id']}/block", headers=headers).status_code == 204
    assert _block_rows() == []


def test_block_self_rejected(client, alice):
    user, headers = alice
    r = client.post(f"/users/{user['id']}/block", headers=headers)
    assert r.status_code == 400
    assert r.json()["detail"] == "You can't block yourself"
    assert _block_rows() == []


def test_block_unknown_user_not_found(client, alice):
    _, headers = alice
    assert client.post("/users/9999/block", headers=headers).status_code == 404
    # nothing to undo: same no-op as unfollow
    assert client.delete("/users/9999/block", headers=headers).status_code == 204


def test_blocked_user_can_block_back(client, alice, bob):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    _block(client, headers, bob_user["id"])
    _block(client, bob_headers, alice_user["id"])
    assert sorted(_block_rows()) == sorted([(alice_user["id"], bob_user["id"]), (bob_user["id"], alice_user["id"])])
    # one side unblocking leaves the other's block standing
    client.delete(f"/users/{bob_user['id']}/block", headers=headers)
    assert client.get(f"/users/{bob_user['id']}", headers=headers).status_code == 404


def test_block_deletes_follows_both_ways_and_unblock_does_not_restore(client, alice, bob):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    client.post(f"/users/{alice_user['id']}/follow", headers=bob_headers)

    _block(client, headers, bob_user["id"])
    with SessionLocal() as db:
        assert db.query(Follow).count() == 0
    assert client.get("/feed", headers=headers).json() == []

    client.delete(f"/users/{bob_user['id']}/block", headers=headers)
    assert client.get(f"/users/{bob_user['id']}", headers=headers).json()["is_following"] is False


def test_block_and_unblock_are_logged(client, alice, bob, caplog):
    alice_user, headers = alice
    bob_user, _ = bob
    with caplog.at_level(logging.INFO, logger="renar_backend.social.blocks"):
        _block(client, headers, bob_user["id"])
        client.delete(f"/users/{bob_user['id']}/block", headers=headers)
    messages = [r.getMessage() for r in caplog.records]
    assert f"user {alice_user['id']} blocked user {bob_user['id']}" in messages
    assert f"user {alice_user['id']} unblocked user {bob_user['id']}" in messages


def test_concurrent_block_keeps_the_first(alice, bob, monkeypatch, caplog):
    """Two simultaneous block requests: the loser's INSERT trips the unique
    pair, which is reported as "already blocked", not an error."""
    alice_user, _ = alice
    bob_user, _ = bob
    with SessionLocal() as db:

        def _lose_the_race():
            raise unique_violation("uq_user_block_pair")

        monkeypatch.setattr(db, "commit", _lose_the_race)
        with caplog.at_level(logging.INFO, logger="renar_backend.social.blocks"):
            assert blocks.block_user(db, alice_user["id"], bob_user["id"]) is False
    assert "kept the first" in caplog.text


# ---------- what a block hides ----------


@pytest.mark.parametrize("blocker", ["alice", "bob"])
def test_profile_media_and_follow_404_both_ways(client, alice, bob, blocker):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    if blocker == "alice":
        _block(client, headers, bob_user["id"])
    else:
        _block(client, bob_headers, alice_user["id"])

    for viewer, target in ((headers, bob_user), (bob_headers, alice_user)):
        for path in (f"/users/{target['id']}", f"/users/{target['id']}/media"):
            r = client.get(path, headers=viewer)
            assert r.status_code == 404
            assert r.json()["detail"] == "User not found"  # same as a user that doesn't exist
        assert client.get(f"/users/{target['id']}/following", headers=viewer).status_code == 404
        assert client.get(f"/users/{target['id']}/followers", headers=viewer).status_code == 404
        assert client.post(f"/users/{target['id']}/follow", headers=viewer).status_code == 404
    with SessionLocal() as db:
        assert db.query(Follow).count() == 0


def test_search_and_follow_lists_exclude_blocked_both_ways(client, alice, bob, carol):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    carol_user, carol_headers = carol
    # carol follows both, and both follow carol
    for target in (alice_user, bob_user):
        client.post(f"/users/{target['id']}/follow", headers=carol_headers)
    client.post(f"/users/{carol_user['id']}/follow", headers=headers)
    client.post(f"/users/{carol_user['id']}/follow", headers=bob_headers)

    _block(client, headers, bob_user["id"])

    def names(path: str, viewer: dict, **params) -> list[str]:
        return sorted(u["username"] for u in client.get(path, params=params, headers=viewer).json())

    assert names("/users/search", headers, q="b") == []
    assert names("/users/search", bob_headers, q="alice") == []
    assert names("/users/search", carol_headers, q="b") == ["bob"]  # third parties are unaffected
    assert names(f"/users/{carol_user['id']}/following", headers) == ["alice"]
    assert names(f"/users/{carol_user['id']}/followers", headers) == ["alice"]
    assert names(f"/users/{carol_user['id']}/following", bob_headers) == ["bob"]
    assert names(f"/users/{carol_user['id']}/followers", bob_headers) == ["bob"]
    assert names(f"/users/{carol_user['id']}/followers", carol_headers) == ["alice", "bob"]


@pytest.mark.regression
def test_comments_by_blocked_user_and_their_reply_subtree_are_hidden(client, alice, bob, carol):
    """Guards the subtree rule: a reply under a hidden comment is hidden too
    (it makes no sense without the comment it answers), while replies by
    other people elsewhere stay."""
    _, headers = alice
    bob_user, bob_headers = bob
    _, carol_headers = carol
    bob_root = _comment(client, bob_headers, "bob root")
    _comment(client, carol_headers, "carol under bob", parent_id=bob_root["id"])
    alice_root = _comment(client, headers, "alice root")
    bob_reply = _comment(client, bob_headers, "bob under alice", parent_id=alice_root["id"])
    _comment(client, carol_headers, "carol under bob's reply", parent_id=bob_reply["id"])
    carol_reply = _comment(client, carol_headers, "carol under alice", parent_id=alice_root["id"])

    _block(client, headers, bob_user["id"])

    seen = _comments(client, headers)
    assert [c["text"] for c in seen] == ["alice root"]
    assert [r["id"] for r in seen[0]["replies"]] == [carol_reply["id"]]

    # and the other way: bob no longer sees alice's thread, nor his reply in it
    assert [c["text"] for c in _comments(client, bob_headers)] == ["bob root"]

    # a third party still sees everything
    assert sorted(c["text"] for c in _comments(client, carol_headers)) == ["alice root", "bob root"]


def test_reply_to_blocked_users_comment_404s_both_ways(client, alice, bob):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    alice_comment = _comment(client, headers, "alice")
    bob_comment = _comment(client, bob_headers, "bob")
    _block(client, headers, bob_user["id"])

    for viewer, parent in ((headers, bob_comment), (bob_headers, alice_comment)):
        r = client.post("/comments", json={**_film(), "text": "hi", "parent_id": parent["id"]}, headers=viewer)
        assert r.status_code == 404
        assert r.json()["detail"] == "Parent comment not found"  # same as a missing comment


def test_reviews_hidden_both_ways(client, alice, bob, carol):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    _, carol_headers = carol
    _review(client, alice_user, headers)
    _review(client, bob_user, bob_headers)
    _block(client, headers, bob_user["id"])

    def authors(viewer: dict) -> list[str]:
        return sorted(r["username"] for r in client.get("/media/reviews", params=_film(), headers=viewer).json())

    assert authors(headers) == ["alice"]
    assert authors(bob_headers) == ["bob"]
    assert authors(carol_headers) == ["alice", "bob"]


def test_unblock_makes_everything_visible_again(client, alice, bob):
    alice_user, headers = alice
    bob_user, bob_headers = bob
    _comment(client, bob_headers, "bob root")
    _review(client, bob_user, bob_headers)
    _block(client, headers, bob_user["id"])
    client.delete(f"/users/{bob_user['id']}/block", headers=headers)

    assert client.get(f"/users/{bob_user['id']}", headers=headers).status_code == 200
    assert client.get(f"/users/{alice_user['id']}", headers=bob_headers).status_code == 200
    assert [c["text"] for c in _comments(client, headers)] == ["bob root"]
    assert len(client.get("/media/reviews", params=_film(), headers=headers).json()) == 1
    assert client.post(f"/users/{bob_user['id']}/follow", headers=headers).status_code == 204


# ---------- cleanup and export ----------


@pytest.mark.parametrize("deleted", ["blocker", "blocked"])
def test_account_deletion_removes_block_rows_on_both_sides(client, alice, bob, deleted):
    alice_user, headers = alice
    bob_user, _ = bob
    _block(client, headers, bob_user["id"])
    hard_delete(alice_user["id"] if deleted == "blocker" else bob_user["id"])
    assert _block_rows() == []


def test_export_lists_my_blocked_users_only(client, alice, bob, carol, tmp_path):
    alice_user, headers = alice
    bob_user, _ = bob
    carol_user, carol_headers = carol
    _block(client, headers, bob_user["id"])
    _block(client, carol_headers, alice_user["id"])  # a block against alice isn't hers to export

    with SessionLocal() as db:
        archive = build_export(db.get(User, alice_user["id"]), db)
    with py7zr.SevenZipFile(io.BytesIO(archive), "r") as zf:
        zf.extractall(path=tmp_path)
    social = json.loads((tmp_path / "social.json").read_text(encoding="utf-8"))
    assert [b["username"] for b in social["blocked_users"]] == ["bob"]
    assert social["blocked_users"][0]["blocked_at"]


# ---------- reactions ----------


def _react(client, headers, method: str, *, base: str) -> set[int]:
    return {client.request(method, f"{base}/{kind}", headers=headers).status_code for kind in ("like", "dislike")}


@pytest.mark.parametrize("blocker_is_author", [True, False])
def test_no_reactions_across_a_block(client, alice, bob, blocker_is_author):
    """What a block hides can't be liked by guessing its id, either way
    round. Taking back a reaction from before the block stays possible."""
    author, author_headers = alice
    other, other_headers = bob
    comment = f"/comments/{_comment(client, author_headers)['id']}"
    review = f"/media/reviews/{_review(client, author, author_headers)['id']}"
    for target in (comment, review):
        assert _react(client, other_headers, "POST", base=target) == {204}

    if blocker_is_author:
        _block(client, author_headers, other["id"])
    else:
        _block(client, other_headers, author["id"])

    for target in (comment, review):
        assert _react(client, other_headers, "POST", base=target) == {404}
        assert _react(client, other_headers, "DELETE", base=target) == {204}


# ---------- follow and block can't cross ----------


def test_the_feed_leaves_out_a_followed_user_on_the_other_side_of_a_block(client, alice, bob):
    """A follow left over from before the pair lock (two requests crossing)
    must still not put the blocked side's activity in the feed."""
    alice_user, headers = alice
    bob_user, bob_headers = bob
    client.post("/media", json={"media_type": "film", "title": "Alien", "status": "completed"}, headers=bob_headers)
    with SessionLocal() as db:
        db.add(UserBlock(blocker_id=bob_user["id"], blocked_id=alice_user["id"]))
        db.add(Follow(follower_id=alice_user["id"], followed_id=bob_user["id"]))
        db.commit()

    assert client.get("/feed", headers=headers).json() == []


def test_following_and_blocking_take_the_same_lock_for_a_pair(alice, bob):
    """The pair lock is one lock whichever side acts: while one transaction
    holds it, the other can't take it, so its check waits for the commit."""
    alice_id, bob_id = alice[0]["id"], bob[0]["id"]
    with SessionLocal() as holder, SessionLocal() as other:
        blocks.lock_pair(holder, alice_id, bob_id)
        low, high = sorted((alice_id, bob_id))
        taken = other.execute(text("SELECT pg_try_advisory_xact_lock(:b, :a)"), {"a": low, "b": high}).scalar()
        assert taken is True  # the reversed keys are another lock: the order is what makes it one
        other.rollback()
        taken = other.execute(text("SELECT pg_try_advisory_xact_lock(:a, :b)"), {"a": low, "b": high}).scalar()
        assert taken is False
        holder.rollback()
        taken = other.execute(text("SELECT pg_try_advisory_xact_lock(:a, :b)"), {"a": low, "b": high}).scalar()
        assert taken is True
        other.rollback()


def test_a_follow_waiting_on_a_block_sees_it_and_is_refused(client, alice, bob):
    """The race itself: bob's block holds the pair lock; alice's follow waits,
    then sees the committed block and answers 404, leaving no follow."""
    alice_user, headers = alice
    bob_user, _ = bob
    result: dict = {}
    with SessionLocal() as blocking:
        blocks.lock_pair(blocking, bob_user["id"], alice_user["id"])
        follower = threading.Thread(
            target=lambda: result.update(
                status=client.post(f"/users/{bob_user['id']}/follow", headers=headers).status_code
            )
        )
        follower.start()
        follower.join(timeout=1)
        assert follower.is_alive()  # waiting on the lock
        assert blocks.block_user(blocking, bob_user["id"], alice_user["id"]) is True  # commits, freeing the lock
    follower.join(timeout=PATIENCE_S)
    assert result == {"status": 404}
    with SessionLocal() as db:
        assert db.query(Follow).count() == 0


def test_hidden_among_no_ids_asks_nothing(client, alice, monkeypatch):
    with SessionLocal() as db:
        monkeypatch.setattr(blocks, "blocked_pair_ids", lambda *_: pytest.fail("no ids: nothing to look up"))
        assert blocks.hidden_among(db, alice[0]["id"], []) == set()
