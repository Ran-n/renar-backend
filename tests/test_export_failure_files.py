#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:24:34.564295
Revised: 2026/12/15 02:13:26.978862

Regression tests for export files left behind by a failed build (the file of a
failed job is removed at once, and the purge removes failed jobs too), and for
the download streaming the file its handler opened, with its length and name.
"""

from datetime import timedelta
from pathlib import Path

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import ExportJob, utcnow
from renar_backend.users import export as export_mod
from renar_backend.users import export_queue

pytestmark = pytest.mark.regression


def _boom(user, db):
    raise RuntimeError("boom")


@pytest.fixture
def exports_dir(tmp_path, monkeypatch):
    monkeypatch.setattr(export_mod, "EXPORTS_ROOT", tmp_path)
    return tmp_path


def _job(user_id: int, **fields) -> None:
    db = SessionLocal()
    try:
        db.add(ExportJob(**{"user_id": user_id, "queued_at": utcnow(), **fields}))
        db.commit()
    finally:
        db.close()


def _job_row(user_id: int) -> ExportJob | None:
    db = SessionLocal()
    try:
        return db.get(ExportJob, user_id)
    finally:
        db.close()


def test_a_failed_build_removes_the_file_its_job_left(alice, exports_dir, monkeypatch):
    user, _headers = alice
    _job(user["id"], finished=False)
    export_mod.write_export(user["id"], b"half-built")
    monkeypatch.setattr(export_queue, "build_export", _boom)
    export_queue._run(user["id"])
    assert not export_mod.export_path(user["id"]).exists()
    job = _job_row(user["id"])
    assert job.finished is True
    assert job.error is not None


def test_a_build_that_wrote_its_file_and_then_failed_removes_it(alice, exports_dir, monkeypatch):
    user, _headers = alice
    _job(user["id"], finished=False)
    monkeypatch.setattr(export_queue, "build_export", lambda user, db: b"archive")

    def write_then_fail(user_id, content):
        export_mod.write_export(user_id, content)
        raise RuntimeError("commit failed")

    monkeypatch.setattr(export_queue, "write_export", write_then_fail)
    export_queue._run(user["id"])
    assert not export_mod.export_path(user["id"]).exists()
    assert _job_row(user["id"]).error is not None


def test_a_failed_re_request_after_an_expired_export_removes_the_old_file(alice, exports_dir, monkeypatch):
    user, _headers = alice
    _job(user["id"], finished=False, completed_at=utcnow() - timedelta(days=30))
    export_mod.write_export(user["id"], b"old and expired")
    monkeypatch.setattr(export_queue, "build_export", _boom)
    export_queue._run(user["id"])
    assert not export_mod.export_path(user["id"]).exists()


def test_the_purge_removes_a_failed_job_and_its_file_one_window_after_it_was_queued(alice, exports_dir):
    user, _headers = alice  # a free account: the window is 7 days
    _job(user["id"], finished=True, error="Export failed", queued_at=utcnow() - timedelta(days=8))
    export_mod.write_export(user["id"], b"left by a crash")
    db = SessionLocal()
    try:
        assert export_mod.purge_expired_exports(db) == 1
    finally:
        db.close()
    assert not export_mod.export_path(user["id"]).exists()
    assert _job_row(user["id"]) is None


def test_the_purge_keeps_a_failed_job_inside_its_window(alice, exports_dir):
    user, _headers = alice
    _job(user["id"], finished=True, error="Export failed", queued_at=utcnow() - timedelta(days=2))
    db = SessionLocal()
    try:
        assert export_mod.purge_expired_exports(db) == 0
    finally:
        db.close()
    assert _job_row(user["id"]).error == "Export failed"


def test_the_purge_keeps_a_ready_export_inside_its_window(alice, exports_dir):
    user, _headers = alice
    _job(user["id"], finished=True, completed_at=utcnow())
    export_mod.write_export(user["id"], b"fresh")
    db = SessionLocal()
    try:
        assert export_mod.purge_expired_exports(db) == 0
    finally:
        db.close()
    assert export_mod.export_path(user["id"]).exists()


def test_a_download_is_the_file_with_its_length_and_name(client, alice, exports_dir):
    user, headers = alice
    _job(user["id"], finished=True, completed_at=utcnow())
    content = b"7z-bytes" * 20000  # more than one chunk
    export_mod.write_export(user["id"], content)
    response = client.get("/export/data/download", headers=headers)
    assert response.status_code == 200
    assert response.content == content
    assert response.headers["content-length"] == str(len(content))
    assert response.headers["content-disposition"].startswith('attachment; filename="renar-export-')
    assert response.headers["content-disposition"].endswith('.7z"')


class _OpenOnly:
    """A path that can only be opened: no stat, no is_file. A handler that stats the file first fails on it."""

    def __init__(self, real: Path):
        self._real = real

    def open(self, mode: str):
        return self._real.open(mode)


def test_a_download_reads_the_file_its_handler_opened(client, alice, exports_dir, monkeypatch, tmp_path):
    user, headers = alice
    real = tmp_path / "opened.7z"
    real.write_bytes(b"opened once")
    monkeypatch.setattr("renar_backend.routers.export.export_is_ready", lambda job, user: True)
    monkeypatch.setattr("renar_backend.routers.export.export_path", lambda user_id: _OpenOnly(real))
    response = client.get("/export/data/download", headers=headers)
    assert response.status_code == 200
    assert response.content == b"opened once"
