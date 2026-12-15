#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:43:58.961999
Revised: 2026/12/15 01:11:11.900150

A row deleted by another request between two steps of one request: the diary
leaves the gone entry out (and its episodes' names), a reaction flip on a
reaction removed meanwhile saves the new one, a review deleted right after its
edit is a 404, an update of a row deleted before its write is a 404 (a list,
a notification, a review), a delete of a row deleted meanwhile answers 204, a
thread and a follow list leave out what was deleted under them, and a
watch-through's rating takes the entry's lock like every other watch write.
"""

import pytest
from _catalog_helpers import catalog_title_id
from _episode_helpers import _show
from _media_helpers import _create
from sqlalchemy import event
from sqlalchemy.exc import SAWarning
from sqlalchemy.orm import Session

from renar_backend.database import SessionLocal, engine
from renar_backend.models import Comment, CommentLike, List, MediaType, Notification, Review, ReviewWhitelist
from renar_backend.routers import comments as comments_router
from renar_backend.routers import diary as diary_router
from renar_backend.routers import social as social_router

pytestmark = pytest.mark.regression


def _film() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id(MediaType.film, 949, "Heat")}


def test_the_diary_leaves_out_an_entry_deleted_between_its_two_reads(client, alice, monkeypatch):
    _, headers = alice
    kept, gone = (_create(client, headers, title=name, status="completed") for name in ("Heat", "Ronin"))
    entries = diary_router._diary_entries

    def _one_deleted(db, rows):
        found = entries(db, rows)
        found.pop(gone["id"])
        return found

    monkeypatch.setattr(diary_router, "_diary_entries", _one_deleted)
    r = client.get("/diary", headers=headers)
    assert r.status_code == 200, r.text
    assert [row["item_id"] for row in r.json()] == [kept["id"]]


def _delete_before_the_flush(model, row_id: int, *, pending: str = "dirty"):
    """A before_flush hook that deletes ``model`` row ``row_id`` from another
    session once, so the flush's UPDATE (``pending="dirty"``) or DELETE
    (``pending="deleted"``) finds no row."""
    fired = []

    def _hook(session, flush_context, instances):
        if fired or not any(isinstance(obj, model) for obj in getattr(session, pending)):
            return
        fired.append(True)
        with SessionLocal() as other:
            other.delete(other.get(model, row_id))
            other.commit()

    return _hook


def test_a_reaction_flipped_after_it_was_removed_is_saved_afresh(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    comment = client.post("/comments", json={**_film(), "text": "A classic."}, headers=alice_headers).json()
    assert client.post(f"/comments/{comment['id']}/like", headers=bob_headers).status_code == 204
    with SessionLocal() as db:
        like_id = db.query(CommentLike.id).filter_by(comment_id=comment["id"]).scalar()
    hook = _delete_before_the_flush(CommentLike, like_id)
    event.listen(Session, "before_flush", hook)
    try:
        r = client.post(f"/comments/{comment['id']}/dislike", headers=bob_headers)
    finally:
        event.remove(Session, "before_flush", hook)
    assert r.status_code == 204, r.text
    with SessionLocal() as db:
        assert [row.value for row in db.query(CommentLike).filter_by(comment_id=comment["id"])] == [-1]


def test_a_review_deleted_right_after_its_edit_is_404(client, alice):
    user, headers = alice
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    review = client.post(
        "/media/reviews", params=_film(), json={"text": "A genuine masterpiece.", "rating": 95}, headers=headers
    ).json()
    fired = []

    def _delete_after_commit(session):
        if fired or session.info.get("deleter"):
            return
        fired.append(True)
        with SessionLocal() as other:
            other.info["deleter"] = True
            other.delete(other.get(Review, review["id"]))
            other.commit()

    event.listen(Session, "after_commit", _delete_after_commit)
    try:
        r = client.patch(
            f"/reviews/{review['id']}", json={"text": "Still a masterpiece.", "rating": 90}, headers=headers
        )
    finally:
        event.remove(Session, "after_commit", _delete_after_commit)
    assert r.status_code == 404, r.text


def test_a_watch_throughs_rating_locks_the_entry(client, alice):
    _, headers = alice
    film = _create(client, headers, status="completed")
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    latest_id = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()[0]["id"]
    statements: list[str] = []

    def _record(conn, cursor, statement, *args):
        statements.append(statement)

    event.listen(engine, "before_cursor_execute", _record)
    try:
        r = client.patch(f"/media/{film['id']}/rewatch-events/{latest_id}", json={"rating": 70}, headers=headers)
    finally:
        event.remove(engine, "before_cursor_execute", _record)
    assert r.status_code == 200, r.text
    assert any("FROM media_items" in s and "FOR UPDATE" in s for s in statements)


def test_the_diary_names_no_episode_of_an_entry_deleted_between_its_reads(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers)
    assert client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers).status_code == 200
    entries = diary_router._diary_entries

    def _show_gone(db, rows):
        found = entries(db, rows)
        found.pop(show["id"])
        return found

    monkeypatch.setattr(diary_router, "_diary_entries", _show_gone)
    r = client.get("/diary", headers=headers)
    assert r.status_code == 200, r.text
    assert show["id"] not in [row["item_id"] for row in r.json()]


def test_a_list_renamed_after_its_delete_answers_404(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Sci-fi"}, headers=headers).json()
    hook = _delete_before_the_flush(List, lst["id"])
    event.listen(Session, "before_flush", hook)
    try:
        r = client.patch(f"/lists/{lst['id']}", json={"name": "Space"}, headers=headers)
    finally:
        event.remove(Session, "before_flush", hook)
    assert r.status_code == 404, r.text
    assert r.json() == {"detail": "Not found"}


def test_a_notification_marked_read_after_its_delete_answers_404(client, alice):
    user, headers = alice
    with SessionLocal() as db:
        note = Notification(user_id=user["id"], title="New episode", body="Episode 1 aired")
        db.add(note)
        db.commit()
        note_id = note.id
    hook = _delete_before_the_flush(Notification, note_id)
    event.listen(Session, "before_flush", hook)
    try:
        r = client.post(f"/notifications/{note_id}/read", headers=headers)
    finally:
        event.remove(Session, "before_flush", hook)
    assert r.status_code == 404, r.text
    assert r.json() == {"detail": "Not found"}


def test_a_review_deleted_before_its_edit_is_saved_answers_404(client, alice):
    user, headers = alice
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    review = client.post(
        "/media/reviews", params=_film(), json={"text": "A genuine masterpiece.", "rating": 95}, headers=headers
    ).json()
    hook = _delete_before_the_flush(Review, review["id"])
    event.listen(Session, "before_flush", hook)
    try:
        r = client.patch(f"/reviews/{review['id']}", json={"text": "Still good.", "rating": 90}, headers=headers)
    finally:
        event.remove(Session, "before_flush", hook)
    assert r.status_code == 404, r.text


def test_a_comment_deleted_by_two_requests_at_once_answers_204(client, alice):
    _, headers = alice
    comment = client.post("/comments", json={**_film(), "text": "Said twice."}, headers=headers).json()
    hook = _delete_before_the_flush(Comment, comment["id"], pending="deleted")
    event.listen(Session, "before_flush", hook)
    try:
        # SQLAlchemy only warns when a delete matches no row (no version column is mapped): the route still answers 204
        with pytest.warns(SAWarning, match="DELETE statement on table"):
            r = client.delete(f"/comments/{comment['id']}", headers=headers)
    finally:
        event.remove(Session, "before_flush", hook)
    assert r.status_code == 204, r.text


def test_a_root_deleted_during_the_thread_read_is_left_out(client, alice, bob, monkeypatch):
    _, alice_headers = alice
    _, bob_headers = bob
    kept = client.post("/comments", json={**_film(), "text": "Kept."}, headers=alice_headers).json()
    gone = client.post("/comments", json={**_film(), "text": "Gone."}, headers=alice_headers).json()
    real_load_thread = comments_router.load_thread

    def _root_removed(db, root_ids):
        by_id, children = real_load_thread(db, root_ids)
        by_id.pop(gone["id"])
        return by_id, children

    monkeypatch.setattr(comments_router, "load_thread", _root_removed)
    r = client.get("/comments", params=_film(), headers=bob_headers)
    assert r.status_code == 200, r.text
    assert [c["id"] for c in r.json()] == [kept["id"]]


def test_a_follower_deleted_during_the_list_read_is_left_out(client, alice, bob, monkeypatch):
    alice_user, alice_headers = alice
    _, bob_headers = bob
    assert client.post(f"/users/{alice_user['id']}/follow", headers=bob_headers).status_code == 204
    monkeypatch.setattr(social_router, "_users_by_id", lambda db, user_ids: {})
    r = client.get(f"/users/{alice_user['id']}/followers", headers=alice_headers)
    assert r.status_code == 200, r.text
    assert r.json() == []
