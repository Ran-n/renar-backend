#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:21.880763
Revised: 2026/12/14 04:36:21.880763

The two places that swallow an IntegrityError on purpose must swallow only
their own unique constraint: a tvdb_id collision in tmdb_store (uq_title_tvdb)
and a concurrent external-image mapping (uq_external_image). Any other
constraint failure is logged by name (never the whole error, whose DETAIL
repeats the refused values) and re-raised.
"""

import logging
from types import SimpleNamespace

import pytest
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.media import image_cache
from renar_backend.models import MediaType, Title
from renar_backend.tmdb import tmdb_store

_SECRET_VALUE = "secret-value@example.com"


class _FakeOrig(Exception):
    sqlstate = "23505"  # unique_violation

    def __init__(self, constraint: str):
        super().__init__(
            f"duplicate key value violates unique constraint {constraint!r}\nDETAIL: Key ({_SECRET_VALUE})"
        )
        self.diag = SimpleNamespace(constraint_name=constraint)


def _integrity(constraint: str) -> IntegrityError:
    return IntegrityError("INSERT INTO t (a) VALUES (%(a)s)", {"a": _SECRET_VALUE}, _FakeOrig(constraint))


@pytest.fixture
def db(client):
    session = SessionLocal()
    try:
        yield session
    finally:
        session.rollback()
        session.close()


def _failing_savepoint(constraint: str):
    def _begin_nested(*args, **kwargs):
        raise _integrity(constraint)

    return _begin_nested


def test_a_tvdb_collision_is_kept_quietly(db, monkeypatch, caplog):
    title = Title(title="B", media_type=MediaType.tv_show, tmdb_id=11)
    monkeypatch.setattr(db, "begin_nested", _failing_savepoint("uq_title_tvdb"))

    with caplog.at_level(logging.INFO, logger=tmdb_store._log.name):
        tmdb_store._sync_tvdb_id(db, title, 42)

    assert title.tvdb_id is None
    assert "collides with another title" in caplog.text


def test_another_unique_violation_on_a_title_is_re_raised_and_logged(db, monkeypatch, caplog):
    title = Title(title="B", media_type=MediaType.tv_show, tmdb_id=11)
    monkeypatch.setattr(db, "begin_nested", _failing_savepoint("uq_title_key"))

    with caplog.at_level(logging.ERROR, logger=tmdb_store._log.name), pytest.raises(IntegrityError):
        tmdb_store._sync_tvdb_id(db, title, 42)

    assert "sqlstate 23505, constraint uq_title_key" in caplog.text
    assert _SECRET_VALUE not in caplog.text


def _an_image(image_hash: str, image_id: int):
    return SimpleNamespace(id=image_id, hash=image_hash)


def test_a_concurrent_external_image_mapping_is_tolerated(db, monkeypatch, caplog):
    monkeypatch.setattr(image_cache, "image_row_for", lambda data, session: _an_image("ab" * 32, 1))
    monkeypatch.setattr(db, "begin_nested", _failing_savepoint("uq_external_image"))

    with caplog.at_level(logging.DEBUG, logger=image_cache._log.name):
        path = image_cache.store_external_image(db, "tmdb", "w500/x.jpg", data=b"bytes")

    assert path == image_cache.image_path("ab" * 32)
    assert "already cached by a concurrent request" in caplog.text


def test_another_constraint_failure_on_an_external_image_is_re_raised_and_logged(db, monkeypatch, caplog):
    """A real foreign-key failure: the image id points at no stored image."""
    monkeypatch.setattr(image_cache, "image_row_for", lambda data, session: _an_image("cd" * 32, 999_999_999))

    with caplog.at_level(logging.ERROR, logger=image_cache._log.name), pytest.raises(IntegrityError):
        image_cache.store_external_image(db, "tmdb", "w500/y.jpg", data=b"other-bytes")

    assert "sqlstate 23503, constraint external_images_image_id_fkey" in caplog.text
