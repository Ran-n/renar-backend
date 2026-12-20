#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 12:08:53.097232
Revised: 2026/12/20 17:56:54.339183

Routes whose target goes away (or whose user's import starts) between the
route's own check and its write: each answers like the target was missing
(404) or the import already running (409), never a 500.
"""

import pytest
from fastapi import HTTPException
from test_comments import _post_comment
from test_lists import _create_list
from test_reviews import _post_review, _whitelist

from renar_backend.database import SessionLocal
from renar_backend.routers import comments, imports, lists, reviews
from renar_backend.social.errors import TargetGone


def _gone(*args, **kwargs):
    raise TargetGone("deleted meanwhile")


def test_reporting_a_comment_deleted_before_the_report_is_written_is_404(client, alice, bob, monkeypatch):
    comment = _post_comment(client, alice[1])
    monkeypatch.setattr(comments, "add_report", _gone)
    assert client.post(f"/comments/{comment['id']}/report", headers=bob[1]).status_code == 404


def test_reporting_a_review_deleted_before_the_report_is_written_is_404(client, alice, bob, monkeypatch):
    _whitelist(alice[0]["id"])
    review = _post_review(client, alice[1]).json()
    monkeypatch.setattr(reviews, "add_report", _gone)
    assert client.post(f"/media/reviews/{review['id']}/report", headers=bob[1]).status_code == 404


def test_a_review_deleted_right_after_a_write_reads_as_404(client):
    with SessionLocal() as db, pytest.raises(HTTPException) as missing:
        reviews._loaded_review(db, 2**31 - 1)
    assert missing.value.status_code == 404


def test_deleting_a_list_deleted_meanwhile_is_404(client, alice, monkeypatch):
    lst = _create_list(client, alice[1])
    monkeypatch.setattr(lists, "lock_list_for_add", lambda db, lst: False)
    assert client.delete(f"/lists/{lst['id']}", headers=alice[1]).status_code == 404


def test_an_upload_while_an_importer_still_runs_for_the_user_is_409(client, alice, monkeypatch):
    importer = imports.IMPORTERS[0]
    monkeypatch.setattr(importer, "is_running", lambda user_id: True)
    files = {"file": ("export.7z", b"7z\xbc\xaf\x27\x1c", "application/x-7z-compressed")}
    r = client.post("/import", files=files, headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (409, "An import is already running")


def test_a_relink_refused_by_another_constraint_is_logged_and_raised(client, monkeypatch, caplog):
    from types import SimpleNamespace

    from _catalog_helpers import seed_title
    from _race_helpers import unique_violation
    from sqlalchemy.exc import IntegrityError

    from renar_backend.models import MediaType, Title
    from renar_backend.routers import media

    with SessionLocal() as db:
        existing = db.get(Title, seed_title(db, MediaType.film, tmdb_id=949, title="Heat"))
        item = SimpleNamespace(user_id=2**31 - 1, title_ref=None)

        def refused_flush():
            raise unique_violation("ck_some_other_rule")

        monkeypatch.setattr(db, "flush", refused_flush)
        with pytest.raises(IntegrityError):
            media._relink_to_existing(item, existing, db)
    assert "relinking a library entry failed on a constraint that is not a duplicate" in caplog.text


def _watch_gone(*args, **kwargs):
    from renar_backend.catalog.watch_places import WatchNotFound

    raise WatchNotFound("removed since the check")


def test_placing_a_watch_removed_since_the_check_is_404(client, alice, monkeypatch):
    from test_watch_places import _film

    from renar_backend.routers import media

    film = _film(client, alice[1], status="completed")
    event_id = client.get(f"/media/{film['id']}/rewatch-events", headers=alice[1]).json()[0]["id"]
    monkeypatch.setattr(media, "set_film_place", _watch_gone)
    monkeypatch.setattr(media, "set_event_place", _watch_gone)
    place = {"screen": "cinema"}
    assert client.put(f"/media/{film['id']}/watch-place", json=place, headers=alice[1]).status_code == 404
    path = f"/media/{film['id']}/rewatch-events/{event_id}/place"
    assert client.put(path, json=place, headers=alice[1]).status_code == 404
