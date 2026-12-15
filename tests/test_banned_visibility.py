#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 23:20:00.000000
Revised: 2026/12/15 18:25:12.116638

A banned account is hidden everywhere it would show: search, the profile
(410 with a neutral notice, nothing about the account), its library, the
activity feed, follower and following lists, title comments and reviews, and
it can't be replied to. Unbanning brings every one of them back.
"""

import contextlib
from datetime import timedelta

import pytest
from _catalog_helpers import catalog_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import ReviewWhitelist, User, utcnow
from renar_backend.users import export_queue


def _film() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")}


SUSPENDED = {"detail": "This account is suspended"}


def _set_banned(user_id: int, banned: bool) -> None:
    with SessionLocal() as db:
        db.get(User, user_id).banned = banned
        db.commit()


def _comment_texts(client, headers) -> list[str]:
    return [c["text"] for c in client.get("/comments", params=_film(), headers=headers).json()]


def _review_names(client, headers) -> list[str]:
    return [r["username"] for r in client.get("/media/reviews", params=_film(), headers=headers).json()]


def _comment(client, headers, text: str) -> dict:
    r = client.post("/comments", json={**_film(), "text": text}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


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


@pytest.fixture
def bob_has_a_film(client, bob):
    _, bob_headers = bob
    r = client.post(
        "/media",
        json={"media_type": "film", "title": "Alien", "runtime_minutes": 117, "status": "completed"},
        headers=bob_headers,
    )
    assert r.status_code in (200, 201), r.text


def test_a_banned_profile_answers_410_with_only_the_notice(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    _set_banned(bob_user["id"], True)
    r = client.get(f"/users/{bob_user['id']}", headers=headers)
    assert r.status_code == 410
    assert r.json() == SUSPENDED
    assert "bob" not in r.text  # no username, reason or dates
    _set_banned(bob_user["id"], False)
    assert client.get(f"/users/{bob_user['id']}", headers=headers).json()["username"] == "bob"


def test_a_banned_account_is_left_out_of_search_until_unbanned(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    _set_banned(bob_user["id"], True)
    assert client.get("/users/search", params={"q": "b"}, headers=headers).json() == []
    _set_banned(bob_user["id"], False)
    assert [u["username"] for u in client.get("/users/search", params={"q": "b"}, headers=headers).json()] == ["bob"]


def test_a_banned_library_answers_410_and_comes_back_on_unban(client, alice, bob, bob_has_a_film):
    _, headers = alice
    bob_user, _ = bob
    _set_banned(bob_user["id"], True)
    r = client.get(f"/users/{bob_user['id']}/media", headers=headers)
    assert r.status_code == 410 and r.json() == SUSPENDED
    _set_banned(bob_user["id"], False)
    assert len(client.get(f"/users/{bob_user['id']}/media", headers=headers).json()) == 1


def test_a_banned_account_leaves_the_feed_and_the_follow_lists(client, alice, bob, bob_has_a_film):
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    assert client.post(f"/users/{bob_user['id']}/follow", headers=alice_headers).status_code == 204
    assert client.post(f"/users/{alice_user['id']}/follow", headers=bob_headers).status_code == 204
    assert len(client.get("/feed", headers=alice_headers).json()) >= 1

    _set_banned(bob_user["id"], True)
    assert client.get("/feed", headers=alice_headers).json() == []
    assert client.get(f"/users/{alice_user['id']}/followers", headers=alice_headers).json() == []
    assert client.get(f"/users/{alice_user['id']}/following", headers=alice_headers).json() == []
    assert client.get(f"/users/{bob_user['id']}/followers", headers=alice_headers).status_code == 410

    _set_banned(bob_user["id"], False)
    assert len(client.get("/feed", headers=alice_headers).json()) >= 1
    assert [
        u["username"] for u in client.get(f"/users/{alice_user['id']}/followers", headers=alice_headers).json()
    ] == ["bob"]


def test_a_banned_accounts_comments_leave_the_title_page_and_cannot_be_replied_to(client, alice, bob):
    _, alice_headers = alice
    bob_user, bob_headers = bob
    comment = _comment(client, bob_headers, "A classic.")
    assert _comment_texts(client, alice_headers) == ["A classic."]

    _set_banned(bob_user["id"], True)
    assert _comment_texts(client, alice_headers) == []
    reply = client.post(
        "/comments",
        json={**_film(), "text": "Agreed.", "parent_id": comment["id"]},
        headers=alice_headers,
    )
    assert reply.status_code == 404

    _set_banned(bob_user["id"], False)
    assert _comment_texts(client, alice_headers) == ["A classic."]


def test_a_banned_accounts_reviews_leave_the_title_page_until_unbanned(client, alice, bob):
    _, alice_headers = alice
    bob_user, bob_headers = bob
    _review(client, bob_user, bob_headers)
    assert _review_names(client, alice_headers) == ["bob"]

    _set_banned(bob_user["id"], True)
    assert _review_names(client, alice_headers) == []

    _set_banned(bob_user["id"], False)
    assert _review_names(client, alice_headers) == ["bob"]


def test_banned_accounts_are_left_out_of_the_follow_counts(client, alice, bob):
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    assert client.post(f"/users/{bob_user['id']}/follow", headers=alice_headers).status_code == 204
    assert client.get(f"/users/{bob_user['id']}", headers=bob_headers).json()["followers"] == 1
    _set_banned(alice_user["id"], True)
    assert client.get(f"/users/{bob_user['id']}", headers=bob_headers).json()["followers"] == 0
    _set_banned(alice_user["id"], False)
    assert client.get(f"/users/{bob_user['id']}", headers=bob_headers).json()["followers"] == 1


def _standing(client, headers) -> dict:
    return client.get("/stats/ranking", params={"metric": "watch_time"}, headers=headers).json()


def _premium(user_id: int) -> None:
    with SessionLocal() as db:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=30)
        db.commit()


def test_banned_accounts_do_not_count_in_the_ranking(client, alice, bob):
    """The rank and the total leave a banned account out, and unbanning counts it again."""
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    _premium(alice_user["id"])
    _premium(bob_user["id"])
    # two titles: a runtime is kept per title, so one shared title would give both 200
    for headers, title, minutes in ((alice_headers, "Heat", 200), (bob_headers, "Alien", 300)):
        r = client.post(
            "/media",
            json={"media_type": "film", "title": title, "status": "completed", "runtime_minutes": minutes},
            headers=headers,
        )
        assert r.status_code in (200, 201), r.text
    assert (_standing(client, alice_headers)["rank"], _standing(client, alice_headers)["total_users"]) == (2, 2)
    _set_banned(bob_user["id"], True)
    assert (_standing(client, alice_headers)["rank"], _standing(client, alice_headers)["total_users"]) == (1, 1)
    _set_banned(bob_user["id"], False)
    assert (_standing(client, alice_headers)["rank"], _standing(client, alice_headers)["total_users"]) == (2, 2)


def test_a_banned_account_leaves_my_blocked_list_until_unbanned(client, alice, bob):
    alice_user, alice_headers = alice
    bob_user, _ = bob
    assert client.post(f"/users/{bob_user['id']}/block", headers=alice_headers).status_code == 204
    assert [u["username"] for u in client.get("/users/blocked", headers=alice_headers).json()] == ["bob"]
    _set_banned(bob_user["id"], True)
    assert client.get("/users/blocked", headers=alice_headers).json() == []
    _set_banned(bob_user["id"], False)
    assert [u["username"] for u in client.get("/users/blocked", headers=alice_headers).json()] == ["bob"]


def test_a_banned_authors_review_and_comment_refuse_reactions_and_reports(client, alice, bob):
    """Like, dislike and report on a banned author's comment or review answer 404,
    the same as a missing one; unbanning lets the reaction through again."""
    _, alice_headers = alice
    bob_user, bob_headers = bob
    comment = _comment(client, bob_headers, "A classic.")
    review = _review(client, bob_user, bob_headers)
    targets = [f"/comments/{comment['id']}", f"/media/reviews/{review['id']}"]
    _set_banned(bob_user["id"], True)
    for target in targets:
        for action in ("like", "dislike", "report"):
            r = client.post(f"{target}/{action}", headers=alice_headers)
            assert r.status_code == 404, (target, action)
    _set_banned(bob_user["id"], False)
    assert client.post(f"{targets[0]}/like", headers=alice_headers).status_code == 204


def test_the_admin_listing_still_shows_a_banned_account(client, admin_enabled, bob):
    """Admins must see banned accounts to review and unban them: only the public
    surfaces leave them out."""
    bob_user, _ = bob
    _set_banned(bob_user["id"], True)
    r = client.get("/admin/users", headers=admin_enabled)
    assert r.status_code == 200
    assert "bob" in r.text


@contextlib.contextmanager
def _ready_export(user_id: int):
    """A finished export for the user: its job row and its archive file, both removed after."""
    from renar_backend.database import SessionLocal
    from renar_backend.models import ExportJob
    from renar_backend.users.export import export_path

    path = export_path(user_id)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"7z-test")
    with SessionLocal() as db:
        job = db.get(ExportJob, user_id)
        job.finished, job.error, job.completed_at = True, None, utcnow()
        db.commit()
    try:
        yield
    finally:
        path.unlink(missing_ok=True)


def test_a_banned_account_can_export_its_own_data_and_nothing_else(client, alice, monkeypatch):
    """GDPR access and portability: a banned account keeps its own export (request,
    status, download) with the token it already holds; every other route still
    answers 403 with the ban. Before the export is ready the download answers 404
    with its own detail; once ready it is served."""
    alice_user, headers = alice
    _set_banned(alice_user["id"], True)
    # the queue's worker must not build the export before the "not ready" check below
    monkeypatch.setattr(export_queue, "_run", lambda _user_id: None)
    assert client.post("/export/data", headers=headers).status_code == 202
    assert client.get("/export/data/status", headers=headers).status_code == 200
    not_ready = client.get("/export/data/download", headers=headers)
    assert (not_ready.status_code, not_ready.json()["detail"]) == (404, "No export ready for this account")
    with _ready_export(alice_user["id"]):
        served = client.get("/export/data/download", headers=headers)
    assert served.status_code == 200
    assert served.headers["content-disposition"].startswith('attachment; filename="renar-export-')
    r = client.get("/media", headers=headers)
    assert r.status_code == 403
    assert r.json()["detail"] == "This account has been banned"


def test_a_banned_reactors_likes_and_dislikes_leave_the_counts_until_unbanned(client, alice, bob):
    """A banned account's like or dislike on a comment or review isn't counted; the
    reactor's own view and the author's view both drop it, and unbanning counts it again."""
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    comment = _comment(client, alice_headers, "A classic.")
    review = _review(client, alice_user, alice_headers)
    assert client.post(f"/comments/{comment['id']}/like", headers=bob_headers).status_code == 204
    assert client.post(f"/media/reviews/{review['id']}/dislike", headers=bob_headers).status_code == 204

    def counts() -> tuple:
        thread = client.get("/comments", params=_film(), headers=alice_headers).json()
        reviews = client.get("/media/reviews", params=_film(), headers=alice_headers).json()
        return (thread[0]["likes"], reviews[0]["dislikes"])

    assert counts() == (1, 1)
    _set_banned(bob_user["id"], True)
    assert counts() == (0, 0)
    _set_banned(bob_user["id"], False)
    assert counts() == (1, 1)
