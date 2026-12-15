#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:22.067610
Revised: 2026/12/15 12:12:39.570197

update_check.py's stale-lock takeover when another taker gets in between the
judgement and the removal, and a disk error while the release is saved: no
partial tarball is left in the work dir.
"""

import contextlib
import logging
import os
import time
from pathlib import Path

import pytest

from renar_backend import update_check
from renar_backend.update_check import UpdateError, UpdateStatus


def _stale_lock(tmp_path: Path) -> Path:
    path = update_check._lock_path(tmp_path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('{"pid": 1}', encoding="utf-8")
    old = time.time() - update_check.STALE_LOCK_SECONDS - 60
    os.utime(path, (old, old))
    return path


def _another_taker_after_the_judgement(monkeypatch, path: Path) -> None:
    """The first time anything moves, unlinks or replaces ``path`` (the stale
    takeover), another taker removes the stale lock and takes it afresh, the
    interleaving a takeover must survive. Later calls pass straight through."""
    real_replace, real_unlink = os.replace, os.unlink
    fired: list[bool] = []

    def another_taker() -> None:
        if not fired:
            fired.append(True)
            real_unlink(path)
            path.write_text('{"pid": 2}', encoding="utf-8")

    def replace(src, dst, *args, **kwargs):
        if Path(src) == path:
            another_taker()
        return real_replace(src, dst, *args, **kwargs)

    def unlink(target, *args, **kwargs):
        if Path(target) == path:
            another_taker()
        return real_unlink(target, *args, **kwargs)

    monkeypatch.setattr(os, "replace", replace)
    monkeypatch.setattr(os, "unlink", unlink)


def test_a_fresh_lock_taken_between_the_judgement_and_the_removal_is_not_deleted(tmp_path, monkeypatch):
    """Regression: _clear_stale checked the stale file, then unlinked the path, so a
    fresh lock taken in between was deleted with it."""
    path = _stale_lock(tmp_path)
    _another_taker_after_the_judgement(monkeypatch, path)

    assert update_check.lock_active(tmp_path) is True
    assert path.read_text(encoding="utf-8") == '{"pid": 2}'
    assert list(path.parent.iterdir()) == [path]  # no moved-aside copy is left behind


def test_a_stale_lock_that_cannot_be_moved_aside_counts_as_held(tmp_path, monkeypatch, caplog):
    path = _stale_lock(tmp_path)

    def denied(*args, **kwargs):
        raise PermissionError(13, "Access is denied")

    monkeypatch.setattr(os, "replace", denied)

    with caplog.at_level(logging.ERROR, logger=update_check._log.name):
        assert update_check.lock_active(tmp_path) is True

    assert path.exists()
    assert "could not clear the stale self-update lock" in caplog.text


def test_a_disk_error_while_saving_the_release_leaves_no_partial_tarball(tmp_path, monkeypatch, caplog):
    """Regression: only HTTP errors and UpdateError unlinked the partial download,
    so an OSError (a full disk) left it in the work dir."""
    monkeypatch.setattr(update_check, "_http", contextlib.nullcontext)
    monkeypatch.setattr(update_check, "_expected_sum", lambda client, url, name: "ab")
    monkeypatch.setattr(update_check, "_signed_statement", lambda *args, **kwargs: None)

    def _disk_full(client, url, dest):
        dest.write_bytes(b"partial")
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(update_check, "_download", _disk_full)
    status = UpdateStatus(mode=update_check.MODE_TARBALL, current_version="0.1.0")
    status.latest_version = "0.2.0"
    status.checksum_url = status.signature_url = status.tarball_url = "https://forge.test/x"
    tarball = tmp_path / "renar-backend-0.2.0.tar.gz"

    with (
        caplog.at_level(logging.ERROR, logger=update_check._log.name),
        pytest.raises(UpdateError, match="Couldn't save the release"),
    ):
        update_check._fetch_checked(status, tarball)

    assert not tarball.exists()


def test_a_fresh_lock_that_cannot_be_linked_back_stays_aside_and_counts_as_held(tmp_path, monkeypatch, caplog):
    aside, path = tmp_path / "update.lock.x.stale", tmp_path / "update.lock"
    aside.write_text("fresh")

    def no_link(src, dst):
        raise OSError("links not allowed here")

    monkeypatch.setattr(update_check.os, "link", no_link)
    with caplog.at_level(logging.ERROR, logger="renar_backend.update_check"):
        assert update_check._put_back(aside, path) is True
    assert aside.exists() and not path.exists()
    assert "could not be put back" in caplog.text


def test_a_partial_download_that_cannot_be_removed_is_logged(tmp_path, monkeypatch, caplog):
    tarball = tmp_path / "release.tar.gz"

    def no_unlink(self, missing_ok=False):
        raise OSError("in use")

    monkeypatch.setattr(Path, "unlink", no_unlink)
    with caplog.at_level(logging.ERROR, logger="renar_backend.update_check"):
        update_check._discard(tarball)  # logged, never raised: it mustn't hide the error behind it
    assert "could not remove the partial download" in caplog.text
