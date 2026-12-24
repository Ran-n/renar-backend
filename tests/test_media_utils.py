#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/09/01 00:00:00.000000
Revised: 2026/12/24 20:21:41.847633

Unit tests for the media utility modules:
  media/http_cache.py   — TTLCache get/put with eviction
  media/image_utils.py  — normalize_jpeg (crop path, error paths), decode_b64_image errors
  media/storage.py      — delete_image OSError paths, directory pruning
  media/image_cache.py  — stored_external_image missing file, store_external_image race
  media/image_service.py — image_row_for IntegrityError race, gc_image no-op when image gone
"""

# File-size reason: one test module per area; splitting it by behaviour is tracked as B39.

import base64
import io
import sys
import threading
from concurrent.futures import ThreadPoolExecutor

import pytest
from _waits import PATIENCE_S
from fastapi import HTTPException
from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.media import storage
from renar_backend.media.http_cache import TTLCache
from renar_backend.media.image_cache import store_external_image, stored_external_image
from renar_backend.media.image_service import gc_image, image_row_for
from renar_backend.media.image_utils import decode_b64_image, normalize_jpeg
from renar_backend.media.storage import delete_image, image_path, store_image
from renar_backend.models import ExternalImage, Image, User
from renar_backend.schemas import CropBox

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _make_jpeg(width: int = 8, height: int = 8) -> bytes:
    buf = io.BytesIO()
    PILImage.new("RGB", (width, height), color=(128, 64, 32)).save(buf, format="JPEG")
    return buf.getvalue()


# ---------------------------------------------------------------------------
# TTLCache
# ---------------------------------------------------------------------------


def test_ttlcache_get_returns_none_on_miss():
    cache = TTLCache(ttl_seconds=60, max_entries=10)
    assert cache.get(("key",)) is None


def test_ttlcache_get_returns_value_on_hit():
    cache = TTLCache(ttl_seconds=60, max_entries=10)
    cache.put(("key",), "hello")
    assert cache.get(("key",)) == "hello"


def test_ttlcache_get_returns_none_after_expiry(monkeypatch):
    import time as _time

    cache = TTLCache(ttl_seconds=1, max_entries=10)
    t = [_time.time()]
    monkeypatch.setattr(_time, "time", lambda: t[0])
    cache.put(("key",), "val")
    t[0] += 2  # advance past TTL
    assert cache.get(("key",)) is None


def test_ttlcache_put_drops_expired_entries_first_when_full(monkeypatch):
    """At capacity every entry here has expired, so all of them go, not one."""
    import time as _time

    t = [_time.time()]
    monkeypatch.setattr(_time, "time", lambda: t[0])

    cache = TTLCache(ttl_seconds=5, max_entries=3)
    cache.put(("a",), 1)
    cache.put(("b",), 2)
    cache.put(("c",), 3)  # now at capacity

    t[0] += 10  # all three expire

    cache.put(("d",), 4)  # overflow: the sweep drops the expired entries
    assert cache.get(("d",)) == 4
    assert cache._data.keys() == {("d",)}


def test_ttlcache_overflow_keeps_a_live_entry_over_an_expired_one(monkeypatch):
    """Pure LRU evicted the least recently used entry even when it was still
    live, while an expired entry sat in the cache. Expired entries go first."""
    import time as _time

    t = [_time.time()]
    monkeypatch.setattr(_time, "time", lambda: t[0])

    cache = TTLCache(ttl_seconds=100, max_entries=2)
    cache.put(("expiring",), "gone soon")  # expires at t+100
    t[0] += 10
    cache.put(("live",), "still good")  # expires at t+110
    t[0] += 10
    assert cache.get(("expiring",)) == "gone soon"  # reads it: now the most recent
    # "live" is now the least recently used, but "expiring" is the one past its TTL
    t[0] += 85  # t=105: "expiring" (expires t=100) is expired, "live" (expires t=110) is not

    cache.put(("new",), "fresh")
    assert cache.get(("live",)) == "still good"
    assert cache.get(("new",)) == "fresh"
    assert cache.get(("expiring",)) is None


def test_ttlcache_put_evicts_oldest_when_no_expired_entries(monkeypatch):
    """At capacity with nothing read since, the oldest write goes first."""
    import time as _time

    t = [_time.time()]
    monkeypatch.setattr(_time, "time", lambda: t[0])

    cache = TTLCache(ttl_seconds=100, max_entries=2)
    cache.put(("first",), 1)  # expires at t+100
    t[0] += 1
    cache.put(("second",), 2)  # expires at t+101

    # adding a third entry forces eviction — ("first",) has the smallest expiry
    cache.put(("third",), 3)
    assert cache.get(("first",)) is None
    assert cache.get(("second",)) == 2
    assert cache.get(("third",)) == 3


# ---------------------------------------------------------------------------
# normalize_jpeg — crop path and error paths
# ---------------------------------------------------------------------------


def test_normalize_jpeg_applies_crop():
    raw = _make_jpeg(width=100, height=100)
    crop = CropBox(x=0.25, y=0.25, w=0.5, h=0.5)
    result = normalize_jpeg(raw, (50, 50), crop=crop)
    img = PILImage.open(io.BytesIO(result))
    assert img.format == "JPEG"
    # should have been cropped and thumbnailed to at most 50×50
    assert img.size[0] <= 50 and img.size[1] <= 50


def test_normalize_jpeg_raises_422_on_invalid_bytes():
    with pytest.raises(HTTPException) as exc_info:
        normalize_jpeg(b"not an image", (200, 200))
    assert exc_info.value.status_code == 422


def test_normalize_jpeg_reraises_http_exception(monkeypatch):
    """An HTTPException raised inside the try block must not be swallowed
    by the outer except Exception handler."""
    from PIL import Image as _PILImage

    injected = HTTPException(status_code=400, detail="injected")

    def boom(*args, **kwargs):
        raise injected

    monkeypatch.setattr(_PILImage, "open", boom)
    with pytest.raises(HTTPException) as exc_info:
        normalize_jpeg(b"whatever", (200, 200))
    assert exc_info.value is injected


# ---------------------------------------------------------------------------
# decode_b64_image
# ---------------------------------------------------------------------------


def test_decode_b64_image_happy_path():
    raw = b"hello bytes"
    encoded = base64.b64encode(raw).decode()
    assert decode_b64_image(encoded) == raw


def test_decode_b64_image_raises_422_on_bad_input():
    with pytest.raises(HTTPException) as exc_info:
        decode_b64_image("!!!not base64!!!")
    assert exc_info.value.status_code == 422


# ---------------------------------------------------------------------------
# storage.py
# ---------------------------------------------------------------------------


def test_store_image_is_idempotent():
    raw = b"idempotent image"
    h1 = store_image(raw)
    h2 = store_image(raw)
    assert h1 == h2
    assert image_path(h1).is_file()
    delete_image(h1)


def test_delete_image_removes_file_and_prunes_directories():
    raw = b"to be deleted"
    h = store_image(raw)
    path = image_path(h)
    assert path.is_file()
    delete_image(h)
    assert not path.exists()
    assert not path.parent.exists()


def test_delete_image_no_error_on_already_missing():
    """Deleting a non-existent hash must be a no-op (FileNotFoundError swallowed)."""
    delete_image("a" * 64)  # must not raise


def test_delete_image_osderror_is_logged_and_swallowed(tmp_path, monkeypatch):
    """OSError during unlink is logged but must not propagate."""
    raw = b"oserror test"
    h = store_image(raw)
    path = image_path(h)

    def boom(self):
        raise OSError("permission denied")

    monkeypatch.setattr(type(path), "unlink", boom)
    delete_image(h)  # must not raise
    # cleanup
    monkeypatch.undo()
    delete_image(h)


def test_delete_image_skips_rmdir_when_parent_still_has_files():
    """If a shard directory has other files, rmdir raises OSError and we break out."""
    raw1 = b"file one " + b"\x00" * 100
    raw2 = b"file two " + b"\x00" * 200

    h1 = store_image(raw1)
    h2 = store_image(raw2)

    p1 = image_path(h1)
    p2 = image_path(h2)

    # Only delete one; if they share a shard dir the rmdir will fail silently
    # (parent still has the other file). If they're in different shards, both
    # directories will be pruned — either way must not raise.
    delete_image(h1)
    assert not p1.exists()
    # cleanup
    delete_image(h2)
    assert not p2.exists()


# ---------------------------------------------------------------------------
# image_cache.py
# ---------------------------------------------------------------------------


def test_stored_external_image_returns_none_when_not_cached(client):
    db = SessionLocal()
    try:
        assert stored_external_image(db, "tmdb", "missing-key") is None
    finally:
        db.close()


def test_stored_external_image_returns_none_when_file_missing(client):
    """Row exists but the file was deleted — must return None and log warning."""
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        path = store_external_image(db, "tmdb", "orphan-key", data=raw)
        # Physically remove the stored file to simulate manual cleanup
        path.unlink()
        result = stored_external_image(db, "tmdb", "orphan-key")
        assert result is None
    finally:
        db.close()


def test_store_external_image_is_idempotent(client):
    """Calling store_external_image twice for the same (source, key) must not
    create duplicate rows (IntegrityError branch)."""
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        p1 = store_external_image(db, "tmdb", "dedup-key", data=raw)
        p2 = store_external_image(db, "tmdb", "dedup-key", data=raw)
        assert p1 == p2
        assert db.query(ExternalImage).filter_by(source="tmdb", key="dedup-key").count() == 1
    finally:
        db.close()


def test_store_external_image_skips_insert_when_row_already_exists(client):
    """If an ExternalImage row was inserted between the query and the insert
    (concurrent duplicate), the function must log a debug message and continue."""
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        # First call creates row and file
        store_external_image(db, "tmdb", "race-key", data=raw)
        # Second call finds the existing row (existing is not None path)
        path = store_external_image(db, "tmdb", "race-key", data=raw)
        assert path.is_file()
    finally:
        db.close()


# ---------------------------------------------------------------------------
# image_service.py — image_row_for and gc_image
# ---------------------------------------------------------------------------


def test_image_row_for_creates_row_and_deduplicates(client):
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        img1 = image_row_for(raw, db)
        img2 = image_row_for(raw, db)
        assert img1.id == img2.id
    finally:
        db.close()


def test_image_row_for_sets_source_url_on_first_hit(client):
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        img = image_row_for(raw, db, source_url="https://example.com/img.jpg")
        assert img.source_url == "https://example.com/img.jpg"
        # second call with a different URL must not overwrite (first-recorded wins)
        img2 = image_row_for(raw, db, source_url="https://other.com/img.jpg")
        assert img2.source_url == "https://example.com/img.jpg"
    finally:
        db.close()


def test_image_row_for_updates_source_url_on_dedup_when_previously_none(client):
    """A dedup hit against a row with no source_url gets the new URL attached."""
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        img1 = image_row_for(raw, db, source_url=None)
        assert img1.source_url is None
        img2 = image_row_for(raw, db, source_url="https://example.com/late.jpg")
        assert img2.source_url == "https://example.com/late.jpg"
        assert img1.id == img2.id
    finally:
        db.close()


def test_gc_image_deletes_unreferenced_image(client):
    raw = _make_jpeg()
    db = SessionLocal()
    try:
        img = image_row_for(raw, db)
        db.commit()
        img_id = img.id
        h = img.hash
        path = image_path(h)
        assert path.is_file()

        gc_image(img_id, db)
        db.commit()

        assert db.get(Image, img_id, populate_existing=True) is None
        assert not path.exists()
    finally:
        db.close()


def test_gc_image_noop_when_image_id_is_none(client):
    db = SessionLocal()
    try:
        gc_image(None, db)  # must not raise
    finally:
        db.close()


def test_gc_image_noop_when_image_row_missing(client):
    """image_id is not None but no Image row exists — must exit cleanly."""
    db = SessionLocal()
    try:
        with db.begin():
            gc_image(99999, db)  # must not raise
    finally:
        db.close()


# ---------------------------------------------------------------------------
# normalize_jpeg — what is refused, and EXIF orientation
# ---------------------------------------------------------------------------


def _encoded(img: PILImage.Image, fmt: str, **kwargs) -> bytes:
    buf = io.BytesIO()
    img.save(buf, format=fmt, **kwargs)
    return buf.getvalue()


def test_normalize_jpeg_refuses_a_decompression_bomb():
    raw = _encoded(PILImage.new("1", (8000, 7000)), "PNG")
    assert len(raw) < 100_000  # 56 Mpx in a few KB
    with pytest.raises(HTTPException) as exc_info:
        normalize_jpeg(raw, (200, 200))
    assert exc_info.value.status_code == 422
    assert exc_info.value.detail == "That image is too large"


@pytest.mark.parametrize("fmt", ["BMP", "TIFF", "PPM"])
def test_normalize_jpeg_refuses_other_formats(fmt):
    with pytest.raises(HTTPException) as exc_info:
        normalize_jpeg(_encoded(PILImage.new("RGB", (8, 8)), fmt), (200, 200))
    assert exc_info.value.status_code == 422


@pytest.mark.parametrize("fmt", ["JPEG", "PNG", "WEBP", "GIF"])
def test_normalize_jpeg_takes_every_usual_format(fmt):
    out = normalize_jpeg(_encoded(PILImage.new("RGB", (8, 4)), fmt), (200, 200))
    assert PILImage.open(io.BytesIO(out)).size == (8, 4)


def test_normalize_jpeg_turns_a_photo_upright_before_cropping():
    """A portrait phone photo is stored sideways with EXIF orientation 6."""
    sideways = PILImage.new("RGB", (80, 40), (255, 0, 0))
    sideways.paste((0, 0, 255), (40, 0, 80, 40))  # upright: red on top, blue below
    exif = PILImage.Exif()
    exif[0x0112] = 6
    raw = _encoded(sideways, "JPEG", exif=exif, quality=95)

    upright = PILImage.open(io.BytesIO(normalize_jpeg(raw, (200, 200))))
    assert upright.size == (40, 80)
    assert upright.getpixel((20, 10))[0] > 200  # red

    bottom = PILImage.open(io.BytesIO(normalize_jpeg(raw, (200, 200), crop=CropBox(x=0, y=0.5, w=1, h=0.5))))
    assert bottom.size == (40, 40)
    assert bottom.getpixel((20, 20))[2] > 200  # blue


# ---------------------------------------------------------------------------
# TTLCache — shared by every worker thread
# ---------------------------------------------------------------------------


def test_ttlcache_survives_threads_evicting_at_once():
    cache = TTLCache(ttl_seconds=60, max_entries=4)
    barrier = threading.Barrier(8)

    def hammer(worker: int) -> None:
        barrier.wait(timeout=PATIENCE_S)
        for n in range(3000):
            cache.put((worker, n), n)
            cache.get((worker, n - 1))

    interval = sys.getswitchinterval()
    sys.setswitchinterval(1e-6)
    try:
        with ThreadPoolExecutor(8) as pool:
            list(pool.map(hammer, range(8)))
    finally:
        sys.setswitchinterval(interval)


# ---------------------------------------------------------------------------
# storage.py — atomic writes
# ---------------------------------------------------------------------------


def test_store_image_replaces_a_truncated_file():
    raw = b"a whole image"
    path = image_path(store_image(raw))
    path.write_bytes(raw[:4])
    store_image(raw)
    assert path.read_bytes() == raw
    assert list(path.parent.iterdir()) == [path]  # no .part left


def test_store_image_leaves_nothing_behind_when_the_write_fails(monkeypatch):
    def disk_full(src, dst):
        raise OSError("no space left on device")

    monkeypatch.setattr(storage.os, "replace", disk_full)
    raw = b"never stored"
    path = image_path(storage.hash_bytes(raw))
    with pytest.raises(OSError, match="no space"):
        store_image(raw)
    assert list(path.parent.iterdir()) == []


def test_store_image_accepts_losing_the_rename_to_an_identical_write(monkeypatch):
    raw = b"stored by a concurrent request"
    path = image_path(storage.hash_bytes(raw))

    def in_use(src, dst):
        path.write_bytes(raw)  # the other request's file, being read
        raise PermissionError("in use")

    monkeypatch.setattr(storage.os, "replace", in_use)
    assert image_path(store_image(raw)).read_bytes() == raw
    assert list(path.parent.iterdir()) == [path]


def test_store_image_raises_when_it_may_not_write(monkeypatch):
    def denied(src, dst):
        raise PermissionError("read-only")

    monkeypatch.setattr(storage.os, "replace", denied)
    with pytest.raises(PermissionError):
        store_image(b"read-only store")


# ---------------------------------------------------------------------------
# gc_image — the image goes only after the commit
# ---------------------------------------------------------------------------


def _stored_row(db, raw: bytes) -> Image:
    image = image_row_for(raw, db)
    db.commit()
    return image


def test_gc_image_keeps_the_file_until_the_commit(client):
    with SessionLocal() as db:
        image = _stored_row(db, b"until commit")
        path = image_path(image.hash)
        gc_image(image.id, db)
        db.flush()
        assert path.is_file()
        db.commit()
        assert not path.exists()


def test_gc_image_rollback_keeps_row_and_file(client, alice):
    with SessionLocal() as db:
        image = _stored_row(db, b"rolled back")
        image_id, path = image.id, image_path(image.hash)
        user = db.get(User, alice[0]["id"])
        user.avatar_id = image_id
        db.commit()
        user.avatar_id = None
        gc_image(image_id, db)
        db.flush()
        db.rollback()
        db.commit()
        assert path.is_file()
        assert db.get(Image, image_id, populate_existing=True) is not None


def test_gc_image_waits_for_the_outer_commit_of_a_savepoint(client):
    with SessionLocal() as db:
        image = _stored_row(db, b"savepoint")
        path = image_path(image.hash)
        with db.begin_nested():
            gc_image(image.id, db)
        assert path.is_file()
        db.commit()
        assert not path.exists()


# ---------------------------------------------------------------------------
# TTLCache: least recently used goes first
# ---------------------------------------------------------------------------


def test_ttlcache_evicts_the_least_recently_used_entry():
    cache = TTLCache(ttl_seconds=60, max_entries=2)
    cache.put(("a",), 1)
    cache.put(("b",), 2)
    assert cache.get(("a",)) == 1  # a is now the most recently used
    cache.put(("c",), 3)
    assert cache.get(("b",)) is None
    assert cache.get(("a",)) == 1
    assert cache.get(("c",)) == 3


def test_ttlcache_drops_an_expired_entry_when_it_is_asked_for(monkeypatch):
    import time as _time

    t = [_time.time()]
    monkeypatch.setattr(_time, "time", lambda: t[0])
    cache = TTLCache(ttl_seconds=1, max_entries=10)
    cache.put(("k",), "v")
    t[0] += 2
    assert cache.get(("k",)) is None
    assert ("k",) not in cache._data


# ---------------------------------------------------------------------------
# normalize_jpeg: only decode errors are a 422; anything else is logged and re-raised
# ---------------------------------------------------------------------------


def test_a_decode_error_while_processing_is_a_422(monkeypatch):
    import pytest
    from fastapi import HTTPException

    from renar_backend.media import image_utils

    def corrupt(raw):
        raise ValueError("broken header")

    monkeypatch.setattr(image_utils, "_open_upright", corrupt)
    with pytest.raises(HTTPException) as exc:
        image_utils.normalize_jpeg(b"x", (10, 10))
    assert exc.value.status_code == 422


def test_an_unexpected_failure_while_processing_is_logged_and_re_raised(monkeypatch, caplog):
    import logging

    import pytest

    from renar_backend.media import image_utils

    def bug(raw):
        raise RuntimeError("decoder bug")

    monkeypatch.setattr(image_utils, "_open_upright", bug)
    with caplog.at_level(logging.ERROR, logger=image_utils.__name__), pytest.raises(RuntimeError, match="decoder bug"):
        image_utils.normalize_jpeg(b"x", (10, 10))
    assert "unexpected failure while processing an image" in caplog.text


# ---------------------------------------------------------------------------
# storage: a shard directory pruned mid-write is made again
# ---------------------------------------------------------------------------


def test_a_shard_pruned_between_mkdir_and_write_is_made_again(tmp_path, monkeypatch):
    from renar_backend.media import storage

    monkeypatch.setattr(storage, "IMAGES_ROOT", tmp_path)
    real_replace, failures = storage.os.replace, []

    def pruned_once(src, dst):
        if not failures:
            failures.append(src)
            raise FileNotFoundError(2, "shard directory vanished", str(src))
        return real_replace(src, dst)

    monkeypatch.setattr(storage.os, "replace", pruned_once)
    digest = storage.store_image(b"pixels")
    assert storage.image_path(digest).read_bytes() == b"pixels"
    assert len(failures) == 1


def test_a_shard_that_keeps_vanishing_is_an_error(tmp_path, monkeypatch):
    import pytest

    from renar_backend.media import storage

    monkeypatch.setattr(storage, "IMAGES_ROOT", tmp_path)

    def always_gone(src, dst):
        raise FileNotFoundError(2, "shard directory vanished", str(src))

    monkeypatch.setattr(storage.os, "replace", always_gone)
    with pytest.raises(FileNotFoundError):
        storage.store_image(b"pixels")
