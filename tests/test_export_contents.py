#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.904543
Revised: 2026/12/01 10:28:33.709493

What a personal-data export holds (every category the account's owner made),
and that nothing the export worker meets can end it or strand a file.
"""

import io
import json

import py7zr
import pytest
from _race_helpers import integrity_error
from test_auth import _png_b64_auth
from test_export import _set_premium, _wait_for_ready

from renar_backend.database import SessionLocal
from renar_backend.models import (
    Comment,
    EpisodeCustomStill,
    ExportJob,
    Image,
    LibraryEntry,
    LoginEvent,
    Notification,
    Review,
    ReviewLike,
    ReviewReport,
    User,
    UserReport,
    WatchEvent,
)
from renar_backend.users import accounts, export, export_queue


def _read(archive_bytes: bytes) -> dict[str, bytes]:
    factory = py7zr.io.BytesIOFactory(10_000_000)
    with py7zr.SevenZipFile(io.BytesIO(archive_bytes)) as archive:
        archive.extractall(factory=factory)
    for product in factory.products.values():
        product.seek(0)
    return {name: product.read() for name, product in factory.products.items()}


def _build(user_id: int) -> dict[str, bytes]:
    with SessionLocal() as db:
        return _read(export.build_export(db.get(User, user_id), db))


@pytest.fixture
def busy(client, alice, bob):
    """alice having used everything the export covers; returns her id."""
    (user, headers), (other, _) = alice, bob
    _set_premium(user["id"])
    item = client.post(
        "/media", json={"media_type": "tv_show", "title": "Dark", "url": "https://x.example"}, headers=headers
    ).json()
    client.patch("/auth/profile", json={"avatar_b64": _png_b64_auth(), "email": "new@example.com"}, headers=headers)
    client.put(f"/media/{item['id']}/episodes/1/1", json={"watched": True}, headers=headers).raise_for_status()
    lst = client.post("/lists", json={"name": "Best"}, headers=headers).json()
    client.post(f"/lists/{lst['id']}/items", json={"media_type": "tv_show", "title": "Dark"}, headers=headers)
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, item["id"])
        comment = Comment(user_id=other["id"], title_id=entry.title_id, text="theirs")
        mine = Review(user_id=user["id"], title_id=entry.title_id, text="mine", rating=90)
        theirs = Review(user_id=other["id"], title_id=entry.title_id, text="theirs", rating=10)
        picked = Image(hash="b" * 64, source_url="https://image.tmdb.org/t/p/original/p.jpg")
        lost = Image(hash="c" * 64)
        db.add_all([comment, mine, theirs, picked, lost])
        db.flush()
        entry.custom_poster_image_id = picked.id
        entry.custom_backdrop_image_id = lost.id
        db.add_all([
            EpisodeCustomStill(media_item_id=entry.id, season=1, episode=1, still_image_id=picked.id),
            WatchEvent(media_item_id=entry.id, season=1, episode=1, rating=70),
            ReviewLike(review_id=theirs.id, user_id=user["id"], value=-1),
            ReviewReport(review_id=theirs.id, reporter_id=user["id"], reason="rude"),
            UserReport(reported_user_id=other["id"], reporter_id=user["id"], reason="spam"),
            Notification(user_id=user["id"], title="New", body="Episode"),
            LoginEvent(user_id=user["id"]),
        ])
        db.commit()
        comment_id = comment.id
    client.post(f"/comments/{comment_id}/report", json={"reason": "off topic"}, headers=headers)
    client.put(f"/comments/{comment_id}/like", json={"value": 1}, headers=headers)
    return user["id"]


def test_export_covers_everything_the_owner_made(busy):
    files = _build(busy)
    names = ("profile", "library", "comments", "social", "lists", "reviews", "activity")
    assert {f"{name}.json" for name in names} <= set(files)
    profile, library, lists, reviews, activity = (
        json.loads(files[f"{name}.json"]) for name in ("profile", "library", "lists", "reviews", "activity")
    )
    assert profile["pending_email"] == "new@example.com"
    assert profile["terms_accepted_at"]
    assert library[0]["url"] == "https://x.example"
    assert {event["rating"] for event in library[0]["watch_events"]} >= {70}
    assert lists[0]["name"] == "Best"
    assert [(r["title"], r["text"], r["rating"]) for r in reviews] == [("Dark", "mine", 90)]
    assert activity["review_reactions"][0]["value"] == -1
    assert activity["review_reports"][0]["reason"] == "rude"
    assert activity["profile_reports"][0]["reason"] == "spam"
    assert activity["notifications"][0]["title"] == "New"
    assert activity["logins"] and activity["requests_per_day"] and activity["requests_per_endpoint"]


def test_export_carries_uploaded_images_and_names_picked_ones(busy, caplog):
    files = _build(busy)
    profile, library = json.loads(files["profile.json"]), json.loads(files["library.json"])
    assert files[profile["avatar"]][:2] == b"\xff\xd8"  # the JPEG itself
    assert (
        library[0]["poster"]
        == library[0]["episode_stills"][0]["image"]
        == ("https://image.tmdb.org/t/p/original/p.jpg")
    )
    # a row whose file is gone is named, logged and left out
    assert library[0]["backdrop"] == f"images/{'c' * 64}.jpg"
    assert library[0]["backdrop"] not in files
    assert "has no file in the store" in caplog.text


def test_export_holds_no_secret(busy):
    with SessionLocal() as db:
        password_hash = db.get(User, busy).password_hash
    assert password_hash.encode() not in b"".join(_build(busy).values())


# ---------- the worker ----------


def _broken_session(*args, **kwargs):
    raise RuntimeError("database unreachable")


def test_worker_survives_an_unreachable_database(client, alice, monkeypatch, caplog):
    user, headers = alice
    monkeypatch.setattr(export_queue, "SessionLocal", _broken_session)
    export_queue._run(user["id"])  # must not raise: that would end the worker thread
    assert export_queue.status(user["id"])["state"] == "failed"
    assert "could not record the failed export" in caplog.text
    monkeypatch.undo()
    assert client.post("/export/data", headers=headers).status_code == 202
    assert _wait_for_ready(client, headers)["state"] == "ready"


def test_account_purged_while_its_export_builds_leaves_no_file(client, alice, monkeypatch):
    user, _ = alice
    with SessionLocal() as db:
        db.add(ExportJob(user_id=user["id"]))
        db.commit()
    original = export_queue.build_export

    def _purge_then_build(account, db):
        content = original(account, db)
        db.rollback()
        with SessionLocal() as elsewhere:
            accounts.delete_account(elsewhere.get(User, user["id"]), elsewhere)
        return content

    monkeypatch.setattr(export_queue, "build_export", _purge_then_build)
    export_queue._run(user["id"])
    assert not export.export_path(user["id"]).exists()
    assert export_queue.status(user["id"]) is None


def test_failed_export_without_a_row_leaves_no_file(client, alice, monkeypatch):
    user, _ = alice
    export.write_export(user["id"], b"half")

    def _boom(account, db):
        raise RuntimeError("boom")

    monkeypatch.setattr(export_queue, "build_export", _boom)
    export_queue._run(user["id"])
    assert not export.export_path(user["id"]).exists()


def test_two_first_requests_at_once_conflict_instead_of_failing(client, alice, monkeypatch):
    _, headers = alice
    from sqlalchemy.orm import Session

    original = Session.commit

    def _lose_the_race(self):
        if any(isinstance(row, ExportJob) for row in self.new):
            raise integrity_error()
        original(self)

    monkeypatch.setattr(Session, "commit", _lose_the_race)
    r = client.post("/export/data", headers=headers)
    assert (r.status_code, r.json()["detail"]) == (409, "An export is already in progress")


def test_exported_replies_carry_their_root_s_scope_in_a_fixed_number_of_queries(client, alice):
    """Each reply names the title/season/episode of its thread's root,
    however deep, and the export doesn't query per comment."""
    from sqlalchemy import event

    from renar_backend.database import engine
    from renar_backend.users import export_data

    user, headers = alice

    def thread(text: str, depth: int, **scope) -> None:
        body = {"media_type": "tv_show", "tmdb_id": 555, "title": "Dark", "text": text, **scope}
        parent = client.post("/comments", json=body, headers=headers).json()["id"]
        for level in range(depth):
            reply = {**body, "text": f"{text} reply {level}", "parent_id": parent}
            parent = client.post("/comments", json=reply, headers=headers).json()["id"]

    def export_comments() -> tuple[list[dict], int]:
        seen = []
        listener = lambda *args: seen.append(args[2])  # noqa: E731
        event.listen(engine, "before_cursor_execute", listener)
        try:
            with SessionLocal() as db:
                rows = export_data.comments(db.get(User, user["id"]), db)
        finally:
            event.remove(engine, "before_cursor_execute", listener)
        return rows, len(seen)

    thread("show", 3)
    _, few = export_comments()
    thread("episode", 4, season=1, episode=2)
    rows, more = export_comments()
    assert more == few
    replies = [r for r in rows if r["is_reply"]]
    assert len(replies) == 7
    assert {(r["title"], r["season"], r["episode"]) for r in replies} == {("Dark", None, None), ("Dark", 1, 2)}
