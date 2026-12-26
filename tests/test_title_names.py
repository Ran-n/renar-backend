#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 00:48:13.630119
Revised: 2026/12/26 03:30:40.744887

What a title everybody shares is called: the first import that names one by its
number may give it any name, and that name lasts only until the catalogue's own
details arrive (tmdb/tmdb_store.py, catalog/book_titles.py, users/tvtime_import.py).
"""

import httpx
import pytest
from _catalog_helpers import FILM as MATRIX
from _catalog_helpers import SHOW as THRONES
from _openlibrary_helpers import WORK
from _renar_archive import FILM, SHOW, archive, run_import
from sqlalchemy import event
from test_tvtime_import_gaps import _build_zip, _patch_tmdb, _run

from renar_backend.database import SessionLocal, engine
from renar_backend.models import Episode, Title

pytestmark = pytest.mark.regression


def _names() -> list[str]:
    with SessionLocal() as db:
        return [name for (name,) in db.query(Title.title).order_by(Title.id)]


def _import(user_id: int, row: dict) -> None:
    run_import(user_id, archive(library=[{**row, "title": "Planted", "status": "watching"}]))


@pytest.mark.parametrize(
    ("row", "path", "details"),
    [(FILM, "/movie/603", MATRIX), (SHOW, "/tv/1399", THRONES)],
    ids=["film", "show"],
)
def test_the_name_a_file_gave_a_number_ends_with_the_details(alice, bob, fake_tmdb, row, path, details):
    _import(alice[0]["id"], row)  # TMDB doesn't answer: the file's name is all there is
    assert _names() == ["Planted"]

    fake_tmdb.json[path] = details
    _import(bob[0]["id"], row)

    assert _names() == [row["title"]]
    with SessionLocal() as db:
        assert db.query(Title).one().title_key is None


def test_details_without_a_name_keep_the_stored_one(alice, fake_tmdb):
    fake_tmdb.json["/movie/603"] = {key: value for key, value in MATRIX.items() if key != "title"}
    _import(alice[0]["id"], FILM)
    assert _names() == ["Planted"]


def test_the_name_a_file_gave_a_work_ends_with_open_librarys(alice, bob, fake_openlibrary):
    fake_openlibrary.record_work()
    book = {"source": "books", "ref": WORK}
    fake_openlibrary.error = httpx.ConnectError("down")
    _import(alice[0]["id"], book)
    assert _names() == ["Planted"]

    fake_openlibrary.error = None
    _import(bob[0]["id"], book)

    assert _names() == ["Pride and Prejudice"]


def test_the_name_a_file_gave_a_tvdb_series_ends_with_thetvdbs(alice, bob, monkeypatch):
    planted = {"tv_show_id": "100", "tv_show_name": "Planted", "is_favorited": "0"}
    _patch_tmdb(monkeypatch)  # neither TMDB nor TheTVDB answers
    _run(alice[0]["id"], _build_zip(shows=[planted]))
    assert _names() == ["Planted"]

    episode = {"season": 1, "episode_number": 1, "name": "Pilot"}
    _patch_tmdb(monkeypatch, show_matches={"100": (None, {}, {"name": "Dark", "episodes": [episode]})})
    _run(bob[0]["id"], _build_zip(shows=[planted]))

    assert _names() == ["Dark"]
    with SessionLocal() as db:
        assert db.query(Episode).one().name == "Pilot"


def _open(client, user: tuple[dict, dict]) -> dict:
    with SessionLocal() as db:
        title_id = db.query(Title.id).scalar()
    answer = client.get(f"/catalog/{title_id}", headers=user[1])
    assert answer.status_code == 200, answer.text
    return answer.json()


def test_the_name_a_file_gave_a_work_ends_when_its_page_opens(client, alice, bob, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.error = httpx.ConnectError("down")
    _import(alice[0]["id"], {"source": "books", "ref": WORK})
    assert _names() == ["Planted"]
    fake_openlibrary.error = None

    assert _open(client, bob)["title"] == "Pride and Prejudice"

    assert _names() == ["Pride and Prejudice"]


def test_a_work_open_library_has_no_name_for_keeps_the_stored_one(client, alice, fake_openlibrary):
    fake_openlibrary.error = httpx.ConnectError("down")
    _import(alice[0]["id"], {"source": "books", "ref": WORK})
    fake_openlibrary.error = None
    fake_openlibrary.json[f"/works/{WORK}.json"] = {"key": f"/works/{WORK}"}
    fake_openlibrary.json["/search.json"] = {"docs": []}

    assert _open(client, alice)["title"] == "Planted"

    assert _names() == ["Planted"]
    _import(alice[0]["id"], {"source": "books", "ref": WORK})
    assert _names() == ["Planted"]


def test_a_page_whose_name_is_already_right_writes_no_name(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    _import(alice[0]["id"], {"source": "books", "ref": WORK})
    writes: list[str] = []

    def note(_conn, _cursor, statement, *_rest) -> None:
        if statement.startswith("UPDATE titles"):
            writes.append(statement)

    event.listen(engine, "before_cursor_execute", note)
    try:
        _open(client, alice)
    finally:
        event.remove(engine, "before_cursor_execute", note)
    assert writes == []
