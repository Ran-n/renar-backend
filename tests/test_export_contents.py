#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.904543
Revised: 2026/12/23 21:17:49.881217

What a personal-data export holds (every category the account's owner made),
and that nothing the export worker meets can end it or strand a file.
"""

import io
import json
from datetime import UTC, date, datetime

import py7zr
import pytest
from _catalog_helpers import catalog_title_id, seed_title
from _query_count import recorded_queries
from _race_helpers import fail_commit_adding, integrity_error, unique_violation
from sqlalchemy.exc import IntegrityError
from test_auth import _png_b64_auth
from test_export import _set_premium, _wait_for_ready
from test_renar_import import _register_and_login
from test_renar_import import _wait_for_ready as _import_done

from renar_backend.badge_models import UserBadge, UserStreak
from renar_backend.database import SessionLocal
from renar_backend.models import (
    Author,
    Comment,
    EpisodeCustomStill,
    ExportJob,
    Image,
    LibraryEntry,
    LoginEvent,
    MediaType,
    Notification,
    Review,
    ReviewLike,
    ReviewReport,
    Title,
    TitleAuthor,
    User,
    UserReport,
    WatchEvent,
)
from renar_backend.users import accounts, export, export_data, export_queue, usage_counts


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
    item_id = _use_the_api(client, headers)
    comment_id = _add_rows(item_id, user["id"], other["id"])
    client.post(f"/comments/{comment_id}/report", json={"reason": "off topic"}, headers=headers)
    client.put(f"/comments/{comment_id}/like", json={"value": 1}, headers=headers)
    return user["id"]


def _use_the_api(client, headers) -> int:
    """A show watched, a profile changed and a list made through the API; the show's entry id."""
    item = client.post(
        "/media", json={"media_type": "tv_show", "title": "Dark", "url": "https://x.example"}, headers=headers
    ).json()
    client.patch("/auth/profile", json={"avatar_b64": _png_b64_auth(), "email": "new@example.com"}, headers=headers)
    client.put(f"/media/{item['id']}/episodes/1/1", json={"watched": True}, headers=headers).raise_for_status()
    lst = client.post("/lists", json={"name": "Best"}, headers=headers).json()
    client.post(f"/lists/{lst['id']}/items", json={"media_type": "tv_show", "title": "Dark"}, headers=headers)
    return item["id"]


def _add_rows(item_id: int, user_id: int, other_id: int) -> int:
    """The rows the API can't make directly (another user's comment, reviews,
    images, reports, a notification, a login); the other user's comment id."""
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, item_id)
        comment = Comment(user_id=other_id, title_id=entry.title_id, text="theirs")
        theirs = Review(user_id=other_id, title_id=entry.title_id, text="theirs", rating=10)
        picked = Image(hash="b" * 64, source_url="https://image.tmdb.org/t/p/original/p.jpg")
        lost = Image(hash="c" * 64)
        db.add_all([comment, Review(user_id=user_id, title_id=entry.title_id, text="mine", rating=90), theirs])
        db.add_all([picked, lost])
        db.flush()
        entry.custom_poster_image_id = picked.id
        entry.custom_backdrop_image_id = lost.id
        db.add_all([
            EpisodeCustomStill(media_item_id=entry.id, season=1, episode=1, still_image_id=picked.id),
            WatchEvent(media_item_id=entry.id, season=1, episode=1, rating=70),
            ReviewLike(review_id=theirs.id, user_id=user_id, value=-1),
            ReviewReport(review_id=theirs.id, reporter_id=user_id, reason="rude"),
            UserReport(reported_user_id=other_id, reporter_id=user_id, reason="spam"),
            Notification(user_id=user_id, title="New", body="Episode"),
            LoginEvent(user_id=user_id),
        ])
        db.commit()
        return comment.id


def test_export_covers_everything_the_owner_made(busy):
    usage_counts.flush()  # request counts reach the tables in batches (users/usage_counts.py)
    files = _build(busy)
    names = ("profile", "library", "comments", "social", "lists", "reviews", "badges", "activity")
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


def test_the_badges_are_exported_and_a_file_never_gives_one(client, alice, busy):
    with SessionLocal() as db:
        title_id = db.query(LibraryEntry.title_id).filter(LibraryEntry.user_id == busy).first()[0]
        for day, badge in (
            (1, {"badge_code": "binge", "title_id": title_id, "tier": 2}),
            (7, {"badge_code": "daily_streak", "tier": 7}),
        ):
            db.add(UserBadge(user_id=busy, earned_at=datetime(2026, 12, day, tzinfo=UTC), **badge))
        db.merge(UserStreak(user_id=busy, last_day=date(2026, 12, 7), run_days=7, longest=9))
        db.commit()
        archive = export.build_export(db.get(User, busy), db)
    kept = json.loads(_read(archive)["badges.json"])
    assert [(b["badge"], b["tier"], b["title"] and b["title"]["title"]) for b in kept["badges"]] == [
        ("binge", 2, "Dark"),
        ("daily_streak", 7, None),
    ]
    assert kept["daily_streak"] == {"last_day": "2026-12-07", "run_days": 7, "longest": 9}

    headers = _register_and_login(client, "badge_import")
    upload = {"file": ("renar-export.7z", archive, "application/x-7z-compressed")}
    assert client.post("/import", files=upload, headers=headers).status_code == 202
    assert _import_done(client, headers)["error"] is None
    shelf = client.get("/badges/mine", headers=headers).json()
    assert (shelf["badges"], shelf["streak"]) == ([], {"current": 0, "longest": 0})


def test_an_account_without_badges_exports_none(client, alice):
    with SessionLocal() as db:
        user = db.get(User, alice[0]["id"])
        assert export_data.badges(user, db) == {"badges": [], "daily_streak": None}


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
            raise unique_violation("export_jobs_pkey")
        original(self)

    monkeypatch.setattr(Session, "commit", _lose_the_race)
    r = client.post("/export/data", headers=headers)
    assert (r.status_code, r.json()["detail"]) == (409, "An export is already in progress")


def _thread(client, headers, text: str, *, depth: int, **scope) -> None:
    """A root comment on Dark and ``depth`` nested replies under it."""
    body = {"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 555, "Dark"), "text": text, **scope}
    parent = client.post("/comments", json=body, headers=headers).json()["id"]
    for level in range(depth):
        reply = {**body, "text": f"{text} reply {level}", "parent_id": parent}
        parent = client.post("/comments", json=reply, headers=headers).json()["id"]


def _export_comments(user_id: int) -> tuple[list[dict], int]:
    """The exported comments, and how many queries the export ran."""
    with recorded_queries() as seen, SessionLocal() as db:
        rows = export_data.comments(db.get(User, user_id), db)
    return rows, len(seen)


def test_exported_replies_carry_their_root_s_scope_in_a_fixed_number_of_queries(client, alice):
    """Each reply names the title/season/episode of its thread's root,
    however deep, and the export doesn't query per comment."""
    user, headers = alice
    _thread(client, headers, "show", depth=3)
    _, few = _export_comments(user["id"])
    _thread(client, headers, "episode", depth=4, season=1, episode=2)
    rows, more = _export_comments(user["id"])
    assert more == few
    replies = [r for r in rows if r["is_reply"]]
    assert len(replies) == 7
    assert {(r["title"], r["season"], r["episode"]) for r in replies} == {("Dark", None, None), ("Dark", 1, 2)}


def _book_title(title: str, work_id: str) -> int:
    """A catalog book (its Open Library work id) with the given author, the way a details answer stores one."""
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id=work_id, title=title)
        db.get(Title, title_id).page_count = 474
        author = Author(openlibrary_author_id="OL21594A", name="Jane Austen")
        db.add(author)
        db.flush()
        db.add(TitleAuthor(title_id=title_id, author_id=author.id, position=0))
        db.commit()
    return title_id


def test_export_carries_a_books_identity_authors_and_pages(client, alice):
    user, headers = alice
    body = {
        "media_type": "book",
        "title_id": _book_title("Emma", "OL66562W"),
        "page_count": 474,
        "pages_read": 40,
        "edition_pages": 480,
    }
    assert client.post("/media", json=body, headers=headers).status_code == 201
    (book,) = json.loads(_build(user["id"])["library.json"])
    assert {k: book[k] for k in ("source", "ref", "page_count", "pages_read", "edition_pages")} == {
        "source": "books",
        "ref": "OL66562W",
        "page_count": 474,
        "pages_read": 40,
        "edition_pages": 480,
    }
    assert book["authors"] == [{"source": "authors", "ref": "OL21594A", "name": "Jane Austen"}]


def test_export_names_a_books_edition(client, alice, fake_openlibrary):
    user, headers = alice
    edition = {
        "key": "/books/OL1M",
        "works": [{"key": "/works/OL66554W"}],
        "isbn_13": ["9780141439518"],
        "number_of_pages": 480,
    }
    fake_openlibrary.json["/isbn/9780141439518.json"] = edition
    fake_openlibrary.record_work()
    body = {"media_type": "book", "title_id": _book_title("Pride", "OL66554W"), "isbn": "9780141439518"}
    assert client.post("/media", json=body, headers=headers).status_code == 201
    (book,) = json.loads(_build(user["id"])["library.json"])
    assert book["edition"] == {"source": "editions", "ref": "OL1M", "isbn_13": "9780141439518"}
    assert book["edition_source"] == "isbn"


def test_a_failed_queue_that_is_not_a_duplicate_is_raised(client, alice):
    _, headers = alice
    with fail_commit_adding(ExportJob, integrity_error()), pytest.raises(IntegrityError):
        client.post("/export/data", headers=headers)
