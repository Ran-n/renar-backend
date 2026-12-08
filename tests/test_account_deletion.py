#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/24 12:37:49.855061
Revised: 2026/12/09 00:20:14.598481

Soft-delete account deletion: DELETE /auth/me starts a grace period instead
of purging immediately (see users/accounts.py's request_deletion/
cancel_deletion/purge_expired_deletions and the account_purge periodic task).
"""

import base64
import io
from datetime import timedelta

import pytest
from conftest import PASSWORD, hard_delete, register
from PIL import Image as PILImage
from sqlalchemy.orm import Session

from renar_backend.database import SessionLocal
from renar_backend.models import Image, SiteSettings, User, utcnow
from renar_backend.social.notifier import purge_expired_deletions_once
from renar_backend.users import accounts
from renar_backend.users import export as export_module

pytestmark = pytest.mark.regression


def _user_row(user_id: int) -> User:
    db = SessionLocal()
    try:
        return db.get(User, user_id)
    finally:
        db.close()


def test_delete_me_sets_deletion_requested_at_and_stays_usable(client, alice):
    user, headers = alice
    assert client.delete("/auth/me", headers=headers).status_code == 204

    row = _user_row(user["id"])
    assert row is not None
    assert row.deletion_requested_at is not None

    me = client.get("/auth/me", headers=headers)
    assert me.status_code == 200
    assert me.json()["deletion_requested_at"] is not None


def test_cancel_deletion_endpoint_clears_it(client, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)

    r = client.post("/auth/me/cancel-deletion", headers=headers)
    assert r.status_code == 200
    assert r.json()["deletion_requested_at"] is None
    assert _user_row(user["id"]).deletion_requested_at is None


def test_logging_back_in_auto_cancels_pending_deletion(client, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)
    assert _user_row(user["id"]).deletion_requested_at is not None

    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 200
    assert _user_row(user["id"]).deletion_requested_at is None


# ---------- web-reachable deletion page (no app install required) ----------


def test_account_deletion_page_renders(client):
    r = client.get("/auth/account-deletion")
    assert r.status_code == 200
    assert "Delete your Renar account" in r.text
    assert 'action="/auth/account-deletion"' in r.text


def test_account_deletion_page_may_use_its_own_style_and_form(client):
    """Its inline <style> and the form posting to itself; still no scripts or frames."""
    csp = client.get("/auth/account-deletion").headers["Content-Security-Policy"]
    assert "style-src 'unsafe-inline'" in csp and "form-action 'self'" in csp
    assert "script-src" not in csp and "default-src 'none'" in csp
    assert "style-src" not in client.get("/auth/me").headers["Content-Security-Policy"]


def test_account_deletion_form_starts_grace_period(client, alice):
    user, _ = alice
    r = client.post("/auth/account-deletion", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 200
    assert "Deletion requested" in r.text
    assert _user_row(user["id"]).deletion_requested_at is not None


def test_account_deletion_form_wrong_password_rejected(client, alice):
    user, _ = alice
    r = client.post("/auth/account-deletion", data={"username": "alice", "password": "wrong-password"})
    assert r.status_code == 200
    assert "Deletion requested" not in r.text
    assert _user_row(user["id"]).deletion_requested_at is None


def test_account_deletion_form_unknown_account_same_generic_error(client, alice):
    """No user enumeration: an unknown account and a wrong password for a
    real account must produce the same page."""
    known_wrong = client.post("/auth/account-deletion", data={"username": "alice", "password": "wrong-password"})
    unknown = client.post("/auth/account-deletion", data={"username": "no-such-user", "password": "wrong-password"})
    assert known_wrong.status_code == unknown.status_code == 200
    assert "Incorrect username or password" in known_wrong.text
    assert "Incorrect username or password" in unknown.text


def test_purge_removes_accounts_past_grace_period(client, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)

    db = SessionLocal()
    try:
        row = db.get(User, user["id"])
        row.deletion_requested_at = utcnow() - timedelta(days=999)
        db.commit()
    finally:
        db.close()

    n = purge_expired_deletions_once()
    assert n == 1
    assert _user_row(user["id"]) is None


def test_purge_leaves_accounts_still_within_grace_period(client, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)

    n = purge_expired_deletions_once()
    assert n == 0
    assert _user_row(user["id"]) is not None


def test_purge_respects_admin_configured_grace_days(client, alice):
    from renar_backend import site_settings as site_settings_mod

    db = SessionLocal()
    try:
        from renar_backend.site_settings import get_site_settings

        ss = db.get(SiteSettings, 1) or get_site_settings(db)
        ss.deletion_grace_days = 1
        db.commit()
    finally:
        db.close()
    site_settings_mod.invalidate()  # bypass the 5s TTL cache register()/login() already warmed

    user, headers = alice
    client.delete("/auth/me", headers=headers)
    db = SessionLocal()
    try:
        row = db.get(User, user["id"])
        row.deletion_requested_at = utcnow() - timedelta(days=2)
        db.commit()
    finally:
        db.close()

    n = purge_expired_deletions_once()
    assert n == 1
    assert _user_row(user["id"]) is None


def test_admin_can_cancel_a_pending_deletion(client, alice, admin_enabled):
    user, headers = alice
    client.delete("/auth/me", headers=headers)

    r = client.post(f"/admin/users/{user['id']}/cancel-deletion", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    assert _user_row(user["id"]).deletion_requested_at is None


def test_hard_delete_still_works_regardless_of_pending_deletion_flag(client, alice):
    """accounts.delete_account (the admin hard-delete / purge-job path) must
    still work on an account with no pending deletion at all — the flag is
    optional, not a precondition for the real purge."""
    user, _ = alice
    hard_delete(user["id"])
    assert _user_row(user["id"]) is None


def test_delete_account_gcs_custom_poster_image(client, alice):
    """Deleting an account with a custom poster GCs the image file — covers
    accounts.py's image GC loop (line 124) for poster_image_ids."""
    user, headers = alice

    # Grant premium so we can upload a poster
    with SessionLocal() as db:
        db.get(User, user["id"]).premium_until = utcnow() + timedelta(days=30)
        db.commit()

    # Add a media item and upload a custom poster
    item = client.post("/media", json={"media_type": "film", "title": "Heat", "tmdb_id": 949}, headers=headers).json()
    img = PILImage.new("RGB", (20, 30), (200, 30, 30))
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    b64 = base64.b64encode(buf.getvalue()).decode()
    r = client.put(f"/media/{item['id']}/poster", json={"image_b64": b64}, headers=headers)
    assert r.status_code == 200

    with SessionLocal() as db:
        image_count_before = db.query(Image).count()
    assert image_count_before == 1

    hard_delete(user["id"])
    assert _user_row(user["id"]) is None
    with SessionLocal() as db:
        assert db.query(Image).count() == 0


def test_purge_removes_the_profile_banner_image_too(client, alice):
    from renar_backend.media.image_service import image_row_for
    from renar_backend.media.storage import image_path
    from renar_backend.models import Image

    user, _ = alice
    db = SessionLocal()
    try:
        image = image_row_for(b"banner bytes", db)
        db.get(User, user["id"]).background_id = image.id
        db.commit()
        hash_ = image.hash
    finally:
        db.close()
    assert image_path(hash_).is_file()
    hard_delete(user["id"])
    assert not image_path(hash_).exists()
    db = SessionLocal()
    try:
        assert db.query(Image).count() == 0
    finally:
        db.close()


# ---------- the comment tree goes in bulk, leaves first ----------


def _comment_tree(alice_id: int, bob_id: int) -> dict[str, int]:
    """alice's root comment, with replies stacked beneath it by both users (a
    chain four deep), a second reply from bob, and likes and reports on the way."""
    from renar_backend.models import Comment, CommentLike, CommentReport, MediaType, Title

    db = SessionLocal()
    try:
        title = Title(media_type=MediaType.film, tmdb_id=949, title="Heat")
        db.add(title)
        db.flush()

        def add(user_id: int, parent: Comment | None = None) -> Comment:
            comment = Comment(
                user_id=user_id,
                text="t",
                parent_id=parent.id if parent else None,
                title_id=None if parent else title.id,
            )
            db.add(comment)
            db.flush()
            return comment

        root = add(alice_id)
        bob_reply = add(bob_id, root)
        alice_reply = add(alice_id, bob_reply)
        deepest = add(bob_id, alice_reply)
        side = add(bob_id, root)
        db.add(CommentLike(comment_id=root.id, user_id=bob_id, value=1))
        db.add(CommentLike(comment_id=deepest.id, user_id=alice_id, value=1))
        db.add(CommentReport(comment_id=alice_reply.id, user_id=bob_id, reason="spam"))
        db.commit()
        return {
            "root": root.id,
            "bob_reply": bob_reply.id,
            "alice_reply": alice_reply.id,
            "deepest": deepest.id,
            "side": side.id,
        }
    finally:
        db.close()


def _count_rows(model) -> int:
    db = SessionLocal()
    try:
        return db.query(model).count()
    finally:
        db.close()


def test_deleting_an_account_takes_its_comment_tree_and_their_likes_and_reports(client, alice):
    from renar_backend.models import Comment, CommentLike, CommentReport

    user, _ = alice
    bob = register(client, "bob")
    _comment_tree(user["id"], bob["id"])
    hard_delete(user["id"])

    assert _count_rows(Comment) == 0
    assert _count_rows(CommentLike) == 0
    assert _count_rows(CommentReport) == 0
    assert _user_row(bob["id"]) is not None  # bob's account is untouched; only his comments went


def test_the_comment_tree_is_mapped_with_each_comments_deepest_depth(client, alice):
    from renar_backend.users import accounts

    user, _ = alice
    bob = register(client, "bob")
    ids = _comment_tree(user["id"], bob["id"])
    db = SessionLocal()
    try:
        depths = accounts._comment_depths(db, user["id"])
    finally:
        db.close()
    assert depths == {
        ids["root"]: 0,
        ids["bob_reply"]: 1,
        ids["alice_reply"]: 2,
        ids["deepest"]: 3,
        ids["side"]: 1,
    }


def test_bulk_batches_never_delete_a_parent_before_its_replies(client, alice, monkeypatch):
    """One row per statement: the leaves-first order alone keeps every reply's
    parent foreign key whole, so the purge still completes."""
    from renar_backend.models import Comment
    from renar_backend.users import accounts

    monkeypatch.setattr(accounts, "_DELETE_BATCH", 1)
    user, _ = alice
    bob = register(client, "bob")
    _comment_tree(user["id"], bob["id"])
    hard_delete(user["id"])
    assert _count_rows(Comment) == 0


def _export_file(user_id: int):
    path = export_module.export_path(user_id)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"zip")
    return path


def test_deleting_an_account_removes_its_export_file(alice):
    user, _ = alice
    path = _export_file(user["id"])
    with SessionLocal() as db:
        accounts.delete_account(db.get(User, user["id"]), db)
    assert not path.exists()


def test_a_refused_account_deletion_keeps_the_export_file(alice, monkeypatch):
    """Regression: the export was deleted before the commit, so a deletion the
    database refused still removed the zip the user could download."""
    user, _ = alice
    path = _export_file(user["id"])

    def refuse(self):
        raise RuntimeError("commit refused")

    monkeypatch.setattr(Session, "commit", refuse)
    try:
        with SessionLocal() as db, pytest.raises(RuntimeError, match="commit refused"):
            accounts.delete_account(db.get(User, user["id"]), db)
        assert path.is_file()
    finally:
        path.unlink(missing_ok=True)
