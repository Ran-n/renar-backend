#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:47:58.104245
Revised: 2026/12/14 19:05:57.508963

The importers' guards against hostile or unlucky input: a date at the
calendar's ends, a runtime with hundreds of digits, a title whose key grows
past its column, a same-title race during a Renar import, an archive reader
that cannot start, log lines that must not carry database DETAIL, a TV Time
reply thread cut at the depth a thread shows, and a completed show that is
still airing, which an import moves to watching as the app does.
"""

import io
import logging
from datetime import UTC, datetime

import py7zr
import pytest
from _gdpr_zip import build_gdpr_zip
from sqlalchemy.exc import IntegrityError
from test_renar_import import _import_into, _library_7z
from test_tvtime_import_gaps import _patch_tmdb, _run

from renar_backend.catalog.titles import TITLE_KEY_MAX, TitleSpec, find_or_create_title, find_title, title_key_of
from renar_backend.constants import MAX_REPLY_DEPTH
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, WatchStatus
from renar_backend.users import archive_reader, export_queue, import_jobs, renar_import_library, usage_counts
from renar_backend.users.import_readers import utc_stamp
from renar_backend.users.tvtime_import import _fold_movie_event


def test_a_zoned_date_at_the_calendar_end_is_unreadable_not_an_overflow():
    assert utc_stamp("0001-01-01T00:00:00+01:00") is None
    assert utc_stamp("9999-12-31T23:59:00-01:00") is None
    assert utc_stamp("2020-01-01T10:00:00+01:00") == datetime(2020, 1, 1, 9, tzinfo=UTC)
    assert utc_stamp("0001-01-01T00:00:00") == datetime(1, 1, 1, tzinfo=UTC)


def test_a_movie_runtime_with_hundreds_of_digits_is_left_out_not_a_crash():
    movie: dict = {}
    _fold_movie_event(movie, {"runtime": "9" * 400})  # an int, too big to divide by 60
    assert movie == {}
    _fold_movie_event(movie, {"runtime": "7200"})  # seconds
    assert movie == {"runtime": 120}


def _cannot_start(*args, **kwargs):
    raise FileNotFoundError(2, "No such file or directory")


def _seven_zip() -> bytes:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr("{}", "profile.json")
    return buf.getvalue()


def test_a_7z_worker_that_cannot_start_is_a_failed_reader_not_an_os_error(monkeypatch):
    monkeypatch.setattr(archive_reader.subprocess, "Popen", _cannot_start)
    with pytest.raises(archive_reader.WorkerFailedError):
        archive_reader.read(_seven_zip(), ("profile.json",))


def test_an_upload_whose_7z_worker_cannot_start_is_answered_503(client, alice, monkeypatch):
    _, headers = alice
    monkeypatch.setattr(archive_reader.subprocess, "Popen", _cannot_start)
    r = client.post(
        "/import", files={"file": ("export.7z", _seven_zip(), "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 503


class _Orig(Exception):
    """A driver error as the database writes it: a SQLSTATE, and a DETAIL line quoting the row."""

    sqlstate = "23505"
    diag = None


def _leaky_error() -> IntegrityError:
    orig = _Orig("duplicate key value violates unique constraint\nDETAIL:  Key (name)=(LEAK-7731) already exists.")
    return IntegrityError("INSERT INTO t", {}, orig)


class _FailingSession:
    def __init__(self, error: Exception):
        self.error = error

    def get(self, *args):
        return None

    def add(self, obj):
        pass

    def commit(self):
        raise self.error

    def rollback(self):
        pass

    def close(self):
        pass


def test_a_failed_import_job_write_logs_the_database_summary_not_its_detail(monkeypatch, caplog):
    monkeypatch.setattr(import_jobs, "SessionLocal", lambda: _FailingSession(_leaky_error()))
    with caplog.at_level(logging.WARNING):
        import_jobs.write_job("renar", 1, finished=True)
    assert "sqlstate 23505" in caplog.text
    assert "LEAK-7731" not in caplog.text


def test_a_failed_import_job_write_that_is_not_a_database_error_keeps_its_traceback(monkeypatch, caplog):
    monkeypatch.setattr(import_jobs, "SessionLocal", lambda: _FailingSession(RuntimeError("disk gone")))
    with caplog.at_level(logging.WARNING):
        import_jobs.write_job("renar", 1, finished=True)
    assert "RuntimeError: disk gone" in caplog.text


def test_a_failed_usage_counter_write_logs_the_database_summary_not_its_detail(monkeypatch, caplog):
    def refuse(merged):
        raise _leaky_error()

    monkeypatch.setattr(usage_counts, "_write", refuse)
    usage_counts.count("GET", "/leak", None)
    with caplog.at_level(logging.ERROR):
        assert usage_counts.flush() == 0
    assert "sqlstate 23505" in caplog.text
    assert "LEAK-7731" not in caplog.text


def _refuse_build(user_id: int) -> bool:
    raise _leaky_error()


def test_a_failed_export_logs_the_database_summary_and_records_the_generic_failure(monkeypatch, caplog):
    monkeypatch.setattr(export_queue, "_build", _refuse_build)
    monkeypatch.setattr(export_queue, "delete_export", lambda user_id: None)
    with caplog.at_level(logging.WARNING):
        export_queue._run(999)
    assert "sqlstate 23505" in caplog.text
    assert "LEAK-7731" not in caplog.text
    assert export_queue.status(999)["state"] == "failed"


def _session_down():
    raise RuntimeError("record down")


def test_a_failure_to_record_a_failed_export_does_not_carry_the_database_detail(monkeypatch, caplog):
    monkeypatch.setattr(export_queue, "_build", _refuse_build)
    monkeypatch.setattr(export_queue, "SessionLocal", _session_down)
    with caplog.at_level(logging.ERROR):
        export_queue._run(999)
    assert "could not record the failed export of user_id=999" in caplog.text
    assert "RuntimeError: record down" in caplog.text
    assert "LEAK-7731" not in caplog.text


def _thread(count: int) -> list[dict]:
    """A TV Time self-reply chain: each comment replies to the one before it."""
    return [
        {
            "id": str(i),
            "parent_comment_id": str(i - 1) if i > 1 else "",
            "tv_show_id": "100",
            "comment": f"comment {i}",
            "created_at": "2026-01-01 00:00:00",
        }
        for i in range(1, count + 1)
    ]


@pytest.mark.parametrize("order", ["as_exported", "children_first"])
def test_a_tvtime_thread_is_cut_at_the_depth_a_thread_shows(client, alice, monkeypatch, order):
    user, _ = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {})})
    rows = _thread(10)
    if order == "children_first":
        rows.reverse()
    zip_bytes = build_gdpr_zip(
        shows=[{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}],
        followed=[{"tv_show_id": "100", "archived": "0"}],
        show_comments=rows,
    )
    summary = _run(user["id"], zip_bytes)
    # the root and the replies nested up to MAX_REPLY_DEPTH - 1 are shown; the rest of the thread is counted
    assert (summary["comments"], summary["comments_skipped"]) == (MAX_REPLY_DEPTH, 10 - MAX_REPLY_DEPTH)


def test_a_title_key_is_cut_to_the_column_and_lookups_use_the_same_cut():
    name = "ß" * 300  # casefolds to 600 characters; the column holds 300
    assert TITLE_KEY_MAX == 300
    assert title_key_of(name) == "ss" * 150
    with SessionLocal() as db:
        created = find_or_create_title(db, TitleSpec(MediaType.film, title=name))
        db.commit()
        assert len(created.title_key) == TITLE_KEY_MAX
        assert find_title(db, TitleSpec(MediaType.film, title=name)).id == created.id


def test_a_long_casefold_title_imports_and_matches_its_entry_on_a_second_run(client, alice):
    _, headers = alice
    rows = [{"source": "films", "ref": "not-an-id", "title": "ß" * 300, "status": "watching"}]
    assert _import_into(client, _library_7z(rows), headers)["library_entries"] == 1
    assert _import_into(client, _library_7z(rows), headers)["library_entries"] == 0
    with SessionLocal() as db:
        assert [len(title.title_key) for title in db.query(Title).filter(Title.title == "ß" * 300)] == [300]


def test_a_title_the_user_adds_during_the_import_is_filled_not_a_failed_run(client, alice, monkeypatch):
    user, headers = alice
    real_screen_title = renar_import_library.screen_title
    raced = []

    def add_during_import(db, spec, run):
        if not raced:
            raced.append(spec)
            with SessionLocal() as other:  # the app adds the same title, committed, mid-import
                title = find_or_create_title(other, spec)
                other.add(LibraryEntry(user_id=user["id"], title_id=title.id, status=WatchStatus.watching))
                other.commit()
        return real_screen_title(db, spec, run)

    monkeypatch.setattr(renar_import_library, "screen_title", add_during_import)
    rows = [{"source": "films", "ref": "not-an-id", "title": "Race Film", "status": "watching", "rating": 80}]
    summary = _import_into(client, _library_7z(rows), headers)
    assert raced, "the race did not happen"
    assert summary["library_entries"] == 0
    with SessionLocal() as db:
        assert [entry.rating for entry in db.query(LibraryEntry).filter_by(user_id=user["id"])] == [80]


def test_a_race_row_with_no_entry_left_to_reconcile_into_is_left_out_and_counted(client, alice, monkeypatch):
    user, headers = alice
    real_screen_title = renar_import_library.screen_title
    real_require_account = renar_import_library.require_account
    raced = []

    def add_during_import(db, spec, run):
        if not raced:
            raced.append(spec)
            with SessionLocal() as other:  # the app adds the same title, committed, mid-import
                title = find_or_create_title(other, spec)
                other.add(LibraryEntry(user_id=user["id"], title_id=title.id, status=WatchStatus.watching))
                other.commit()
        return real_screen_title(db, spec, run)

    def delete_the_winner(db, user_id):
        with SessionLocal() as other:  # the entry is gone again before the row looks for it
            other.query(LibraryEntry).filter_by(user_id=user_id).delete()
            other.commit()
        real_require_account(db, user_id)

    monkeypatch.setattr(renar_import_library, "screen_title", add_during_import)
    monkeypatch.setattr(renar_import_library, "require_account", delete_the_winner)
    rows = [{"source": "films", "ref": "not-an-id", "title": "Gone Film", "status": "watching"}]
    summary = _import_into(client, _library_7z(rows), headers)
    assert raced, "the race did not happen"
    assert (summary["library_entries"], summary["library_skipped"]) == (0, 1)


def _airing_show() -> None:
    with SessionLocal() as db:
        db.add(Title(media_type=MediaType.tv_show, tmdb_id=555, title="Dark", show_status="Returning Series"))
        db.commit()


def test_a_completed_entry_on_an_airing_show_is_moved_to_watching_when_an_import_touches_it(client, alice):
    # the app never keeps "completed" on a show still airing (catalog/progress.py), so neither does an import
    user, headers = alice
    _airing_show()
    with SessionLocal() as db:
        title = db.query(Title).filter_by(tmdb_id=555).one()
        db.add(LibraryEntry(user_id=user["id"], title_id=title.id, status=WatchStatus.completed))
        db.commit()
    rows = [{"source": "series", "ref": "555", "title": "Dark", "status": "completed", "rating": 70}]
    _import_into(client, _library_7z(rows), headers)
    with SessionLocal() as db:
        entry = db.query(LibraryEntry).filter_by(user_id=user["id"]).one()
        assert (entry.status, entry.rating) == (WatchStatus.watching, 70)


def test_an_entry_the_import_creates_from_an_old_export_is_corrected_for_an_airing_show(client, alice):
    user, headers = alice
    _airing_show()
    rows = [
        {
            "source": "series",
            "ref": "555",
            "title": "Dark",
            "status": "completed",
            "episode_watches": [{"season": 1, "episode": 1}],
        }
    ]
    _import_into(client, _library_7z(rows), headers)
    with SessionLocal() as db:
        assert db.query(LibraryEntry).filter_by(user_id=user["id"]).one().status == WatchStatus.watching
