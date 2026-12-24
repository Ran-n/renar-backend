#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 15:35:10.542093
Revised: 2026/12/24 20:21:41.812665

Image store and APK store fallbacks: concurrent inserts of the same image
row or external-image mapping, an upload racing the collection of the same
image, a failed commit after an APK was moved into
place, and shard-directory pruning that has to stop at a non-empty folder.
"""

import io
import logging
from concurrent.futures import ThreadPoolExecutor, wait

import pytest
from _race_helpers import commit_elsewhere, hide_selects
from _waits import PATIENCE_S
from sqlalchemy import create_engine, delete, func, select, text, update
from sqlalchemy.exc import IntegrityError, OperationalError
from sqlalchemy.pool import StaticPool

from renar_backend import app_releases
from renar_backend.database import SessionLocal, engine
from renar_backend.media import image_service, storage
from renar_backend.media.image_cache import store_external_image
from renar_backend.media.image_service import gc_image, image_row_for
from renar_backend.models import AppRelease, ExternalImage, Image, User


@pytest.fixture
def db(client):
    session = SessionLocal()
    try:
        yield session
    finally:
        session.rollback()
        session.close()


def _stored(data: bytes) -> str:
    return storage.store_image(data)


# ---------------------------------------------------------------------------
# image_row_for
# ---------------------------------------------------------------------------


def test_image_row_for_adopts_a_concurrently_created_row(db):
    data = b"\xff\xd8 raced image"
    hash_ = _stored(data)
    (winner_id,) = commit_elsewhere(Image(hash=hash_, size_bytes=len(data)))
    hide_selects(db, Image, times=1)

    image = image_row_for(data, db, source_url="https://img.test/a.jpg")

    assert image.id == winner_id
    assert image.source_url == "https://img.test/a.jpg"


def test_image_row_for_keeps_the_winners_source_url(db):
    data = b"\xff\xd8 raced image with url"
    hash_ = _stored(data)
    commit_elsewhere(Image(hash=hash_, size_bytes=len(data), source_url="https://img.test/first.jpg"))
    hide_selects(db, Image, times=1)

    image = image_row_for(data, db, source_url="https://img.test/second.jpg")

    assert image.source_url == "https://img.test/first.jpg"


def test_image_row_for_reraises_when_the_raced_row_cannot_be_found(db):
    data = b"\xff\xd8 vanished image"
    hash_ = _stored(data)
    commit_elsewhere(Image(hash=hash_, size_bytes=len(data)))
    hide_selects(db, Image, times=None)

    with pytest.raises(IntegrityError):
        image_row_for(data, db)


# ---------------------------------------------------------------------------
# collecting an image while somebody uploads the same bytes
# ---------------------------------------------------------------------------


def _dropped_avatar(db, user_id: int, data: bytes) -> Image:
    """An image whose only reference `db` has dropped but not committed."""
    image = image_row_for(data, db)
    user = db.get(User, user_id)
    user.avatar_id = image.id
    db.commit()
    user.avatar_id = None
    gc_image(image.id, db)
    return image


def _upload_avatar(user_id: int, data: bytes) -> None:
    with SessionLocal() as other:
        other.get(User, user_id).avatar_id = image_row_for(data, other).id
        other.commit()


def _avatar_path(user_id: int):
    with SessionLocal() as other:
        user = other.get(User, user_id)
        return storage.image_path(other.get(Image, user.avatar_id).hash)


def test_collection_sees_an_upload_that_found_the_row_before_the_commit(db, alice, bob):
    data = b"attached just before the commit"
    _dropped_avatar(db, alice[0]["id"], data)
    with SessionLocal() as other, ThreadPoolExecutor(1) as pool:
        image_id = image_row_for(data, other).id
        commit = pool.submit(db.commit)  # its collection waits for `other`
        wait([commit], timeout=1)
        other.get(User, bob[0]["id"]).avatar_id = image_id
        other.commit()
        commit.result(timeout=PATIENCE_S)

    assert _avatar_path(bob[0]["id"]).is_file()


def test_upload_during_the_collection_stores_the_file_again(db, alice, bob, monkeypatch):
    """The row was gone and the file not yet: an upload adopted the file,
    which was then deleted under its new row."""
    data = b"uploaded while being collected"
    image = _dropped_avatar(db, alice[0]["id"], data)
    real = image_service.delete_image
    with ThreadPoolExecutor(1) as pool:
        uploads = []

        def delete_during_an_upload(hash_: str) -> None:
            uploads.append(pool.submit(_upload_avatar, bob[0]["id"], data))
            wait(uploads, timeout=1)
            real(hash_)

        monkeypatch.setattr(image_service, "delete_image", delete_during_an_upload)
        db.commit()
        uploads[0].result(timeout=PATIENCE_S)

    path = _avatar_path(bob[0]["id"])
    assert path == storage.image_path(image.hash)
    assert path.read_bytes() == data


def test_collection_finding_the_image_already_collected_does_nothing(db, alice, monkeypatch):
    image = _dropped_avatar(db, alice[0]["id"], b"collected twice")
    real = image_service._lock_key

    def collected_meanwhile(hash_: str) -> int:
        with SessionLocal() as other:
            other.execute(update(User).values(avatar_id=None))
            other.execute(delete(Image).where(Image.hash == hash_))
            other.commit()
        return real(hash_)

    monkeypatch.setattr(image_service, "_lock_key", collected_meanwhile)
    monkeypatch.setattr(image_service, "delete_image", lambda hash_: pytest.fail("not ours to delete"))
    db.commit()

    assert storage.image_path(image.hash).is_file()


def test_failed_collection_is_logged_and_spares_the_request(db, alice, monkeypatch, caplog):
    image = _dropped_avatar(db, alice[0]["id"], b"collection fails")
    busy = []

    def fail(image_id, session):
        busy.append(engine.pool.checkedout())
        raise OperationalError("SELECT ...", {}, Exception("lock timeout"))

    monkeypatch.setattr(image_service, "_is_referenced", fail)
    db.commit()

    # the committing session gave its connection back; what is left is the lock's
    # connection and the collection's own session
    assert busy == [2]
    assert f"image id={image.id} was not collected" in caplog.text
    assert storage.image_path(image.hash).is_file()
    with SessionLocal() as other:
        assert other.get(Image, image.id) is not None
        assert other.get(User, alice[0]["id"]).avatar_id is None


def test_the_file_is_deleted_only_after_its_row_is_committed_away(db, alice, monkeypatch):
    """Regression: the file went before the commit, so a commit that failed left a
    row pointing at a missing file. The row must already be gone when the file goes."""
    image = _dropped_avatar(db, alice[0]["id"], b"deleted after the commit")
    seen = []

    def record(hash_: str) -> None:
        with SessionLocal() as other:
            seen.append(other.get(Image, image.id) is None)

    monkeypatch.setattr(image_service, "delete_image", record)
    db.commit()
    assert seen == [True]


def test_a_file_that_cannot_be_deleted_is_logged_as_an_error_and_spares_the_request(db, alice, monkeypatch, caplog):
    """Regression: an OSError there escaped the hook and turned a committed request
    into a 500. The request now succeeds, and the leftover file is logged at ERROR."""
    image = _dropped_avatar(db, alice[0]["id"], b"file cannot be removed")

    def cannot_delete(hash_: str) -> None:
        raise OSError("permission denied")

    monkeypatch.setattr(image_service, "delete_image", cannot_delete)
    with caplog.at_level(logging.ERROR, logger="renar_backend.media.image_service"):
        db.commit()  # must not raise
    assert f"image id={image.id} was not collected cleanly" in caplog.text
    with SessionLocal() as other:
        assert other.get(Image, image.id) is None


# ---------------------------------------------------------------------------
# store_external_image
# ---------------------------------------------------------------------------


def test_store_external_image_tolerates_a_concurrent_mapping(db):
    data = b"\xff\xd8 tmdb poster"
    other = SessionLocal()
    try:
        image = image_row_for(data, other)
        other.commit()
        commit_elsewhere(ExternalImage(source="tmdb", key="w500/x.jpg", image_id=image.id))
    finally:
        other.close()
    hide_selects(db, ExternalImage, times=1)

    path = store_external_image(db, "tmdb", "w500/x.jpg", data=data)

    assert path.is_file()
    assert db.query(ExternalImage).filter_by(source="tmdb", key="w500/x.jpg").count() == 1


# ---------------------------------------------------------------------------
# delete_image shard pruning
# ---------------------------------------------------------------------------


def test_delete_image_stops_pruning_at_a_non_empty_shard(db):
    # two hashes sharing a top-level shard directory, so the first delete
    # empties the inner dir but must leave the shared outer one alone
    first = b"shard-a"
    hash_a = _stored(first)
    sibling = storage.image_path(hash_a).parent.parent / "zz" / "keep.jpg"
    sibling.parent.mkdir(parents=True, exist_ok=True)
    sibling.write_bytes(b"x")
    try:
        storage.delete_image(hash_a)

        assert not storage.image_path(hash_a).exists()
        assert not storage.image_path(hash_a).parent.exists()
        assert sibling.parent.parent.is_dir()
    finally:
        sibling.unlink()
        sibling.parent.rmdir()
        sibling.parent.parent.rmdir()


# ---------------------------------------------------------------------------
# app_releases.store_upload
# ---------------------------------------------------------------------------


def test_store_upload_removes_the_file_when_the_commit_fails(db, monkeypatch):
    data = b"PK\x03\x04" + b"commit fails" * 8

    def _fail():
        raise RuntimeError("database went away")

    monkeypatch.setattr(db, "commit", _fail)
    # the media folder is shared by the session: earlier tests may have left their own files
    before = set(app_releases.releases_root().glob("*"))

    with pytest.raises(RuntimeError, match="database went away"):
        app_releases.store_upload(db, io.BytesIO(data), app_releases.UploadMeta("android-arm64-v8a", "9.9.9", None))

    assert db.query(AppRelease).count() == 0
    assert set(app_releases.releases_root().glob("*")) == before


def test_a_collection_that_times_out_on_its_lock_leaves_the_pooled_connection_as_it_was(db, monkeypatch):
    """Regression: SET lock_timeout ran outside the try, so a timed-out lock skipped
    the RESET and the pooled connection kept its 5 s limit for its next user."""
    image = image_row_for(b"\xff\xd8 lock times out", db)
    db.commit()  # an orphan: nothing references it, so the collection goes for its lock
    pooled = create_engine(engine.url, poolclass=StaticPool)  # one connection, so the check reads the one used
    monkeypatch.setattr(image_service, "engine", pooled)
    holder = engine.connect()  # another session holds the image's lock for the whole attempt
    holder.execute(select(func.pg_advisory_lock(image_service._lock_key(image.hash))))
    holder.commit()
    with pooled.connect() as conn:
        default = conn.execute(text("SHOW lock_timeout")).scalar()
    try:
        with pytest.raises(OperationalError):
            image_service._collect(image.id)
    finally:
        holder.execute(select(func.pg_advisory_unlock(image_service._lock_key(image.hash))))
        holder.commit()
        holder.close()
    with pooled.connect() as conn:
        assert conn.execute(text("SHOW lock_timeout")).scalar() == default
    pooled.dispose()
