#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:20.381001
Revised: 2026/12/14 04:36:20.381001

Social writes whose insert can be refused by the database: a reaction (comment
or review) and a block. A duplicate on the table's own unique constraint is a
write that already happened (204). A target deleted meanwhile is a 404. Any
other constraint failure is logged by constraint name and re-raised, never
answered as success.
"""

import logging

import pytest
from _catalog_helpers import catalog_title_id
from _race_helpers import fail_commit_adding, foreign_key_violation, unique_violation
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.models import CommentLike, MediaType, ReviewLike, ReviewWhitelist, UserBlock

pytestmark = pytest.mark.regression


def _film() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id(MediaType.film, 949, "Heat")}


def _comment(client, headers) -> int:
    r = client.post("/comments", json={**_film(), "text": "A classic."}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def _review(client, user: dict, headers) -> int:
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    r = client.post(
        "/media/reviews", params=_film(), json={"text": "A genuine masterpiece.", "rating": 95}, headers=headers
    )
    assert r.status_code == 201, r.text
    return r.json()["id"]


# ---------- comment likes ----------


def test_comment_like_refused_by_its_own_duplicate_constraint_is_still_204(client, alice, bob):
    """The same user's concurrent like inserted the row first: the reaction exists, so the answer is 204."""
    _, alice_headers = alice
    _, bob_headers = bob
    comment_id = _comment(client, alice_headers)
    with fail_commit_adding(CommentLike, unique_violation("uq_comment_like")):
        r = client.post(f"/comments/{comment_id}/like", headers=bob_headers)
    assert r.status_code == 204, r.text


def test_comment_like_whose_comment_was_deleted_meanwhile_is_404(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    comment_id = _comment(client, alice_headers)
    with fail_commit_adding(CommentLike, foreign_key_violation("comment_likes_comment_id_fkey")):
        r = client.post(f"/comments/{comment_id}/like", headers=bob_headers)
    assert (r.status_code, r.json()["detail"]) == (404, "Not found")


def test_comment_like_other_constraint_failure_is_logged_and_raised(client, alice, bob, caplog):
    _, alice_headers = alice
    _, bob_headers = bob
    comment_id = _comment(client, alice_headers)
    with (
        caplog.at_level(logging.ERROR),
        fail_commit_adding(CommentLike, unique_violation("some_other_constraint")),
        pytest.raises(IntegrityError),
    ):
        client.post(f"/comments/{comment_id}/like", headers=bob_headers)
    assert "constraint some_other_constraint" in caplog.text


# ---------- review likes ----------


def test_review_like_refused_by_its_own_duplicate_constraint_is_still_204(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    review_id = _review(client, alice[0], alice_headers)
    with fail_commit_adding(ReviewLike, unique_violation("uq_review_like")):
        r = client.post(f"/media/reviews/{review_id}/like", headers=bob_headers)
    assert r.status_code == 204, r.text


def test_review_like_whose_review_was_deleted_meanwhile_is_404(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    review_id = _review(client, alice[0], alice_headers)
    with fail_commit_adding(ReviewLike, foreign_key_violation("review_likes_review_id_fkey")):
        r = client.post(f"/media/reviews/{review_id}/like", headers=bob_headers)
    assert (r.status_code, r.json()["detail"]) == (404, "Not found")


# ---------- blocks ----------


def test_block_refused_by_its_own_duplicate_constraint_is_still_204(client, alice, bob):
    _, alice_headers = alice
    bob_user, _ = bob
    with fail_commit_adding(UserBlock, unique_violation("uq_user_block_pair")):
        r = client.post(f"/users/{bob_user['id']}/block", headers=alice_headers)
    assert r.status_code == 204, r.text


def test_block_of_a_user_deleted_meanwhile_is_404(client, alice, bob):
    _, alice_headers = alice
    bob_user, _ = bob
    with fail_commit_adding(UserBlock, foreign_key_violation("user_blocks_blocked_id_fkey")):
        r = client.post(f"/users/{bob_user['id']}/block", headers=alice_headers)
    assert (r.status_code, r.json()["detail"]) == (404, "User not found")


def test_block_other_constraint_failure_is_logged_and_raised(client, alice, bob, caplog):
    _, alice_headers = alice
    bob_user, _ = bob
    with (
        caplog.at_level(logging.ERROR),
        fail_commit_adding(UserBlock, unique_violation("some_other_constraint")),
        pytest.raises(IntegrityError),
    ):
        client.post(f"/users/{bob_user['id']}/block", headers=alice_headers)
    assert "constraint some_other_constraint" in caplog.text
