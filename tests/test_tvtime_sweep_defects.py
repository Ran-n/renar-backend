#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 08:46:02.385072
Revised: 2026/12/15 08:46:02.385072

Regression tests for the TV Time import sweep: a list's row lock held across title
lookups, a NUL in a list's date-stamped name, comment ids numbered per file, and a
BOM on the first header cell of an export file.
"""

import io
import zipfile

from _gdpr_zip import build_gdpr_zip
from sqlalchemy import select
from sqlalchemy.exc import OperationalError
from test_tvtime_defects import _run_ok
from test_tvtime_import_gaps import _build_zip, _make_list_row, _objects_str, _patch_tmdb

import renar_backend.users.tvtime_import as imports_mod
from renar_backend.database import SessionLocal
from renar_backend.models import Comment, List, ListItem, MediaType, Title
from renar_backend.users.tvtime_export import read_csv


def _seed_title(media_type: MediaType, title: str, tmdb_id: int) -> int:
    db = SessionLocal()
    try:
        shared = Title(media_type=media_type, title=title, tmdb_id=tmdb_id, title_key=None)
        db.add(shared)
        db.commit()
        return shared.id
    finally:
        db.close()


def _seed_list(user_id: int, name: str) -> int:
    db = SessionLocal()
    try:
        lst = List(user_id=user_id, name=name)
        db.add(lst)
        db.commit()
        return lst.id
    finally:
        db.close()


def _probe_list_lock(list_id: int) -> str:
    """'free' when another connection can lock the list row at once, 'locked' when the import holds it."""
    probe = SessionLocal()
    try:
        probe.execute(select(List.id).where(List.id == list_id).with_for_update(nowait=True)).first()
        return "free"
    except OperationalError:
        return "locked"
    finally:
        probe.rollback()
        probe.close()


def test_a_list_row_holds_no_lock_while_its_titles_are_resolved(client, alice, monkeypatch):
    """Regression: the list's row lock was taken before the TMDB/TVDB lookups, so the user's own
    add to the list waited on the import and timed out. The lock now comes after the lookups."""
    user, _headers = alice
    title_id = _seed_title(MediaType.tv_show, "Dark", tmdb_id=555)
    list_id = _seed_list(user["id"], "Mine")
    probes: list[str] = []

    def resolve_series(tvdb_id, db):
        probes.append(_probe_list_lock(list_id))
        return title_id

    monkeypatch.setattr(imports_mod, "_resolve_list_series", resolve_series)
    zip_bytes = _build_zip(lists=[_make_list_row(name="Mine", objects=_objects_str({"type": "series", "id": "100"}))])
    summary = _run_ok(user["id"], zip_bytes)

    assert probes == ["free"]
    assert summary["list_items"] == 1
    db = SessionLocal()
    try:
        assert db.query(ListItem).filter_by(list_id=list_id, title_id=title_id).count() == 1
    finally:
        db.close()


def test_a_list_named_from_its_raw_date_keeps_the_nul_out_of_the_name(client, alice):
    """Regression: the date-stamped fallback name took the raw created_at text, so a NUL in it
    failed the whole run at the flush. It is cleaned like every other name."""
    user, _headers = alice
    zip_bytes = _build_zip(lists=[_make_list_row(name="", created_at="2026-01-0\x001 junk", objects="")])
    summary = _run_ok(user["id"], zip_bytes)

    assert summary.get("error") is None
    db = SessionLocal()
    try:
        names = [lst.name for lst in db.query(List).filter_by(user_id=user["id"])]
    finally:
        db.close()
    assert names == ["Imported list (2026-01-0)"]


def _comment_text_and_parent(text: str) -> tuple[str, str | None]:
    db = SessionLocal()
    try:
        comment = db.query(Comment).filter_by(text=text).one()
        return comment.text, comment.parent.text if comment.parent is not None else None
    finally:
        db.close()


def test_a_reply_finds_its_parent_in_its_own_comment_file(client, alice, monkeypatch):
    """Regression: every comment file numbers its own ids, and one id map served all three, so a
    show reply whose parent id 1 was an episode comment's id was filed under that episode comment.
    A reply's parent is now looked up in its own file."""
    user, _headers = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {})})
    zip_bytes = _build_zip(
        shows=[{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}],
        followed=[{"tv_show_id": "100", "archived": "0"}],
        show_comments=[
            {
                "id": "1",
                "parent_comment_id": "",
                "tv_show_id": "100",
                "comment": "Show root",
                "created_at": "2026-01-01 00:00:00",
            },
            {
                "id": "2",
                "parent_comment_id": "1",
                "tv_show_id": "100",
                "comment": "Show reply",
                "created_at": "2026-01-02 00:00:00",
            },
        ],
        episode_comments=[
            {
                "id": "1",
                "parent_comment_id": "",
                "tv_show_name": "Dark",
                "episode_season_number": "1",
                "episode_number": "1",
                "comment": "Episode root",
                "created_at": "2026-01-01 00:00:00",
            }
        ],
    )
    summary = _run_ok(user["id"], zip_bytes)

    assert summary["comments"] == 3
    assert _comment_text_and_parent("Show reply") == ("Show reply", "Show root")


def test_a_csv_whose_first_cell_starts_with_a_bom_keeps_its_first_column():
    """Regression: the export was read as plain UTF-8, so a BOM kept the first header cell's
    name from matching a column, and the file was refused as damaged."""
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        zf.writestr("user_tv_show_data.csv", "﻿tv_show_id,tv_show_name\r\n100,Dark\r\n".encode())
    with zipfile.ZipFile(io.BytesIO(buf.getvalue())) as zf:
        rows = read_csv(zf, "user_tv_show_data.csv", required=("tv_show_id",))
    assert rows == [{"tv_show_id": "100", "tv_show_name": "Dark"}]


def test_a_csv_without_a_bom_reads_the_same():
    """The BOM-tolerant read leaves a plain file unchanged."""
    zip_bytes = build_gdpr_zip(shows=[{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}])
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        rows = read_csv(zf, "user_tv_show_data.csv", required=("tv_show_id",))
    assert [r["tv_show_id"] for r in rows] == ["100"]
