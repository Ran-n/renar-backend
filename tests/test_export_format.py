#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.358566
Revised: 2026/12/10 22:01:37.122650

The export format version 2 (docs/design-decisions.md "Export format 2"): every
title reference is {"source", "ref", "title", "year"} with no supplier's name
anywhere in an export file, the archive opens with a manifest of this version,
and the importer refuses any archive whose manifest is missing or of another
version, with the detail the frontend translates.
"""

import io
import json

import py7zr
import pytest
from test_export_contents import _build
from test_renar_import import _register_and_login, _wait_for_ready

from renar_backend.database import SessionLocal
from renar_backend.models import Comment, MediaType, Title
from renar_backend.users import export_format, renar_import, renar_import_refs
from renar_backend.users.import_limits import ImportRefusedError

pytestmark = [pytest.mark.contract, pytest.mark.regression]

REFUSAL = "This export is from an older version of Renar and can't be imported"
SUPPLIER_WORDS = ("tmdb", "openlibrary", "tvdb", "wikidata", "imdb")


def _title(**fields) -> Title:
    return Title(**{"title": "T", "year": 1999, **fields})


def _archive(members: dict[str, bytes]) -> bytes:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        for name, content in members.items():
            zf.writestr(content, name)
    return buf.getvalue()


def _manifest(**fields) -> bytes:
    return json.dumps({
        "format": "renar-export",
        "version": 2,
        "exported_at": "2026-12-10T00:00:00+00:00",
        **fields,
    }).encode()


def _keys(value, found: set[str]) -> set[str]:
    """Every key and every "source" value anywhere in a JSON value."""
    if isinstance(value, dict):
        for key, inner in value.items():
            found.add(key)
            if key == "source" and isinstance(inner, str):
                found.add(inner)
            _keys(inner, found)
    elif isinstance(value, list):
        for inner in value:
            _keys(inner, found)
    return found


def test_a_film_series_and_book_name_their_neutral_source_and_supplier_id():
    film = _title(media_type=MediaType.film, tmdb_id=603)
    show = _title(media_type=MediaType.tv_show, tmdb_id=1396)
    book = _title(media_type=MediaType.book, openlibrary_work_id="OL45883W")
    assert export_format.title_ref(film) == {"source": "films", "ref": "603", "title": "T", "year": 1999}
    assert export_format.title_ref(show)["source"] == "series"
    assert export_format.title_ref(show)["ref"] == "1396"
    assert export_format.title_ref(book) == {"source": "books", "ref": "OL45883W", "title": "T", "year": 1999}


def test_a_manual_title_has_no_ref_and_a_missing_title_has_no_values():
    manual = _title(media_type=MediaType.film, tmdb_id=None)
    assert export_format.title_ref(manual)["ref"] is None
    assert export_format.title_ref(None) == {"source": None, "ref": None, "title": None, "year": None}


def test_the_manifest_names_this_format_and_version():
    manifest = export_format.manifest()
    assert set(manifest) == {"format", "version", "exported_at"}
    assert manifest["format"] == "renar-export"
    assert manifest["version"] == 2


def test_the_importer_accepts_only_the_current_manifest():
    assert renar_import_refs.check_manifest({"manifest.json": _manifest()}) is None


@pytest.mark.parametrize(
    "members",
    [
        {},
        {"manifest.json": b"not json"},
        {"manifest.json": b"[]"},
        {"manifest.json": _manifest(version=1)},
        {"manifest.json": _manifest(version=3)},
        {"manifest.json": _manifest(version="2")},
        {"manifest.json": _manifest(version=2.0)},
        {"manifest.json": _manifest(version=True)},
        {"manifest.json": _manifest(format="other")},
        {"manifest.json": b'{"version": 2}'},
    ],
    ids=[
        "no manifest",
        "unreadable",
        "not an object",
        "version 1",
        "version 3",
        "version as text",
        "version as a float",
        "version as a boolean",
        "another format",
        "no format",
    ],
)
def test_an_archive_without_the_current_manifest_is_refused(members):
    with pytest.raises(ImportRefusedError) as refused:
        renar_import_refs.check_manifest(members)
    assert str(refused.value) == REFUSAL


def test_the_upload_answer_for_an_old_export_names_the_refusal():
    old = _archive({"profile.json": b"{}", "library.json": b"[]"})
    assert renar_import.refusal(old) == REFUSAL


def test_the_upload_answer_for_a_current_export_is_no_refusal():
    current = _archive({"manifest.json": _manifest(), "profile.json": b"{}"})
    assert renar_import.refusal(current) is None


def test_an_upload_of_an_old_export_is_answered_422_with_the_detail(client):
    headers = _register_and_login(client, "old_export")
    old = _archive({"profile.json": b"{}", "library.json": b"[]"})
    r = client.post("/import", files={"file": ("renar-export.7z", old, "application/x-7z-compressed")}, headers=headers)
    assert r.status_code == 422, r.text
    assert r.json()["detail"] == REFUSAL


def test_an_export_refused_by_the_run_itself_leaves_the_job_failed_with_the_detail(client):
    headers = _register_and_login(client, "old_run")
    user_id = client.get("/auth/me", headers=headers).json()["id"]
    renar_import.run(user_id, _archive({"profile.json": b"{}"}))
    assert _wait_for_ready(client, headers)["error"] == REFUSAL


def test_an_export_names_no_supplier_in_any_key_or_source(client, alice):
    user, headers = alice
    assert (
        client.post(
            "/media",
            json={"media_type": "film", "title": "Heat", "tmdb_id": 777, "status": "completed"},
            headers=headers,
        ).status_code
        == 201
    )
    files = _build(user["id"])
    assert set(files) >= {"manifest.json", "library.json", "comments.json", "lists.json"}
    for name, content in files.items():
        if not name.endswith(".json"):
            continue  # the uploaded images are bytes, not JSON
        found = _keys(json.loads(content), set())
        for word in SUPPLIER_WORDS:
            assert not any(word in key.lower() for key in found), f"{name} names {word}"


def test_a_manual_series_and_book_have_no_ref_either():
    assert export_format.title_ref(_title(media_type=MediaType.tv_show, tmdb_id=None))["ref"] is None
    assert export_format.title_ref(_title(media_type=MediaType.book, openlibrary_work_id=None))["ref"] is None


@pytest.mark.parametrize(
    ("row", "media_type", "tmdb_id", "work_id"),
    [
        ({"source": "films", "ref": "603"}, MediaType.film, 603, None),
        ({"source": "series", "ref": "1396"}, MediaType.tv_show, 1396, None),
        ({"source": "books", "ref": "OL45883W"}, MediaType.book, None, "OL45883W"),
        ({"source": "books", "ref": "603"}, MediaType.book, None, None),
        ({"source": "films", "ref": 603}, MediaType.film, None, None),
        ({"source": "films", "ref": "0603"}, MediaType.film, None, None),
        ({"source": "films", "ref": "2147483648"}, MediaType.film, None, None),
        ({"source": "films", "ref": None}, MediaType.film, None, None),
        ({"source": "films"}, MediaType.film, None, None),
        ({"source": "movies", "ref": "603"}, None, None, None),
        ({"source": ["films"], "ref": "603"}, None, None, None),
        ({"ref": "603"}, None, None, None),
        ("not a row", None, None, None),
    ],
)
def test_a_row_reads_its_neutral_title_reference_and_ignores_the_rest(row, media_type, tmdb_id, work_id):
    ref = renar_import_refs.title_ref(row)
    assert (ref.media_type, ref.tmdb_id, ref.work_id) == (media_type, tmdb_id, work_id)


def test_a_book_comment_names_its_work_and_is_imported_under_it(client, alice):
    _, headers = alice
    comment = {
        "id": 1,
        "parent_id": None,
        "text": "a fine book",
        "source": "books",
        "ref": "OL45883W",
        "title": "Emma",
        "year": 1815,
        "season": None,
        "episode": None,
        "created_at": "2026-01-02T03:04:05+00:00",
    }
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        zf.writestr(json.dumps({}), "profile.json")
        zf.writestr(json.dumps([]), "library.json")
        zf.writestr(json.dumps([comment]), "comments.json")
    r = client.post(
        "/import", files={"file": ("renar-export.7z", buf.getvalue(), "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, headers)["error"] is None
    with SessionLocal() as db:
        title = db.query(Title).filter(Title.openlibrary_work_id == "OL45883W").one()
        assert (title.media_type, title.title) == (MediaType.book, "Emma")
        assert db.query(Comment).filter(Comment.title_id == title.id, Comment.text == "a fine book").count() == 1
