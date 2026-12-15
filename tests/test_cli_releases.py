#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:48:56.626806
Revised: 2026/12/10 02:48:56.626806

The server's app release commands (release_cli.py) on the real Postgres
test schema: the list the admin App Releases page shows, and a delete that
asks for the id first.
"""

from _cli_helpers import refusal, typed

from renar_backend import release_cli
from renar_backend.database import SessionLocal
from renar_backend.models import AppRelease


def _out(capsys) -> str:
    return capsys.readouterr().out


def _release(version: str, *, signature: str | None = None) -> int:
    with SessionLocal() as db:
        release = AppRelease(
            platform="android-arm64-v8a",
            version=version,
            blake3=version.ljust(64, "b"),
            sha256=version.ljust(64, "s"),
            size_bytes=3 * 1024 * 1024,
            signature=signature,
        )
        db.add(release)
        db.commit()
        return release.id


def test_release_list_newest_first_and_empty(capsys):
    assert release_cli.list_main([]) == 0
    assert _out(capsys) == "No releases uploaded yet.\n"
    _release("0.9.0", signature="sig")
    _release("0.10.0")
    assert release_cli.list_main([]) == 0
    first, second = _out(capsys).splitlines()
    assert "0.10.0" in first and first.endswith("unsigned")
    assert "0.9.0" in second and "3.0 MB" in second and not second.endswith("unsigned")


def test_release_delete_asks_for_the_id(monkeypatch, capsys):
    release_id = _release("0.9.0")
    typed(monkeypatch, "12345\n")
    assert release_cli.delete_main([str(release_id)]) == 1
    assert capsys.readouterr().err.endswith("app-release-delete: the id typed doesn't match; nothing changed\n")
    typed(monkeypatch, f"{release_id}\n")
    assert release_cli.delete_main([str(release_id)]) == 0
    assert "Deleted android-arm64-v8a  0.9.0" in _out(capsys)
    with SessionLocal() as db:
        assert db.query(AppRelease).count() == 0


def test_release_delete_with_yes_and_unknown_id(capsys):
    release_id = _release("0.9.0")
    assert release_cli.delete_main([str(release_id), "--yes"]) == 0
    assert release_cli.delete_main([str(release_id), "--yes"]) == 1
    assert refusal(capsys, "app-release-delete") == "No such release"
