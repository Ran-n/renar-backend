#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:39:53.445744
Revised: 2026/12/15 02:13:26.066253
"""

import csv
import io
import logging
import zipfile
from collections import Counter
from types import SimpleNamespace

import pytest
from sqlalchemy.exc import DataError, IntegrityError

from renar_backend.routers import imports as imports_router
from renar_backend.tvdb import tvdb_store
from renar_backend.users import (
    archive_reader,
    import_jobs,
    import_progress,
    renar_import,
    renar_import_books,
    renar_import_library,
    renar_import_refs,
    renar_import_watches,
    tvtime_export,
    tvtime_import,
)
from renar_backend.users.export_format import MANIFEST
from renar_backend.users.import_limits import (
    LIST_NAME_MAX,
    UnreadableImportError,
    episode_number,
    list_name,
    load_json,
    runtime_minutes,
    season_number,
)


def _zip(members: dict[str, str]) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zf:
        for name, text in members.items():
            zf.writestr(f"gdpr-data/{name}", text)
    return buf.getvalue()


def _post(client, headers, data: bytes, **form):
    return client.post("/import", files={"file": ("export.zip", data, "application/zip")}, data=form, headers=headers)


def _nested(depth: int) -> bytes:
    return b"[" * depth + b"]" * depth


# --- 1. a list name is capped to its column ---------------------------------


def test_a_list_name_over_the_column_is_cut_to_it():
    assert len(list_name("n" * 101)) == LIST_NAME_MAX == 100
    assert tvtime_import._list_name({"name": "n" * 101}) == "n" * 100


# --- 2. a nested manifest or member is a damaged file, not a server error ----


def test_a_nested_manifest_is_refused_with_the_format_refusal_over_http(client, alice, monkeypatch):
    _, headers = alice
    monkeypatch.setattr(renar_import, "detect", lambda data: True)
    monkeypatch.setattr(renar_import.archive_reader, "read", lambda data, names: {MANIFEST: _nested(100_000)})
    r = _post(client, headers, b"not read")
    assert r.status_code == 422
    assert r.json()["detail"] == renar_import_refs.REFUSAL


def test_a_nested_member_is_an_unreadable_file():
    deep = _nested(100_000)
    with pytest.raises(UnreadableImportError):
        load_json({"profile.json": deep}, "profile.json")


def test_check_manifest_refuses_a_nested_manifest_as_a_refusal():
    with pytest.raises(renar_import_refs.ImportRefusedError):
        renar_import_refs.check_manifest({MANIFEST: _nested(100_000)})


# --- 3. the status poll reports a running import first -----------------------


class _FakeImporter:
    def __init__(self, kind, entry):
        self.KIND = kind
        self._entry = entry

    def progress(self, user_id):
        return self._entry


def test_a_running_import_is_reported_before_a_finished_one(monkeypatch):
    finished = {"finished": True, "stage": "Done", import_progress.UPDATED_AT: 9.0}
    running = {"finished": False, "stage": "Matching", import_progress.UPDATED_AT: 1.0}
    monkeypatch.setattr(
        imports_router, "IMPORTERS", [_FakeImporter("renar", finished), _FakeImporter("tvtime", running)]
    )
    assert imports_router._live_status(1) == ("tvtime", running)


def test_the_most_recently_updated_finished_import_is_reported(monkeypatch):
    older = {"finished": True, "stage": "Failed", import_progress.UPDATED_AT: 1.0}
    newer = {"finished": True, "stage": "Done", import_progress.UPDATED_AT: 5.0}
    monkeypatch.setattr(imports_router, "IMPORTERS", [_FakeImporter("renar", older), _FakeImporter("tvtime", newer)])
    assert imports_router._live_status(1) == ("tvtime", newer)


def test_no_live_progress_gives_no_status(monkeypatch):
    monkeypatch.setattr(imports_router, "IMPORTERS", [_FakeImporter("renar", None)])
    assert imports_router._live_status(1) is None


def test_every_update_stamps_its_moment_and_a_new_run_replaces_the_old_entry():
    progress: dict[int, dict] = {}
    import_progress.start(progress, 1, stage="Done", finished=True, error=None, summary={"x": 1})
    first = progress[1][import_progress.UPDATED_AT]
    import_progress.start(progress, 1, stage="Starting", finished=False, error=None, summary=None)
    assert "summary" in progress[1] and progress[1]["summary"] is None
    assert "finished_at" not in progress[1]
    assert progress[1][import_progress.UPDATED_AT] >= first


# --- 4. TV Time names are capped to their columns ----------------------------


def test_a_movie_name_over_the_title_column_is_cut_in_the_movie_pass():
    movies = tvtime_import._movies_from_events([{"movie_name": "m" * 400, "type": "watch"}])
    assert list(movies) == ["m" * 300]


def test_a_show_name_over_the_title_column_is_cut_before_it_is_stored(monkeypatch):
    captured = {}
    monkeypatch.setattr(tvtime_import, "_match_show", lambda tvdb_id, name: (None, {}, None))

    def upsert(req):
        captured["title"], captured["key"] = req.title, req.title_key
        return 1, True, False, False, False

    monkeypatch.setattr(tvtime_import, "_upsert_library_entry", upsert)
    lookups = tvtime_import._ShowLookups({}, set(), {})
    tvtime_import._process_show(1, {"tv_show_id": "1234", "tv_show_name": "s" * 400}, lookups, existing_map={})
    assert len(captured["title"]) == 300
    assert len(captured["key"][1]) <= 300


# --- 5. a film that cannot be dated is a row error, not an aborted run -------


def test_a_film_whose_watch_cannot_be_dated_keeps_its_entry_and_is_also_a_row_error(monkeypatch):
    monkeypatch.setattr(tvtime_import, "_search_movie", lambda name, year: ({"id": 7, "title": "Film"}, False))
    monkeypatch.setattr(tvtime_import, "_upsert_library_entry", lambda req: (5, True, False, False, False))

    def cannot_date(item_id, watched_at, origin):
        raise ValueError("no date")

    monkeypatch.setattr(tvtime_import, "_stamp_film_watch", cannot_date)
    movie = {"year": None, "runtime": None, "watched": True, "watched_at": None}
    item_id, unmatched, is_new, changed, error, duplicate = tvtime_import._process_movie(
        1, "Film", movie, existing_map={}
    )
    assert (item_id, unmatched, is_new, error) == (
        5,
        None,
        True,
        True,
    )  # the entry is written, and the date is an error


# --- 6. a show file missing its id column is a damaged export ----------------


def test_a_show_file_without_its_id_column_is_refused_as_damaged():
    imp = tvtime_import._Import(None, 1, {})
    imp.zf = zipfile.ZipFile(io.BytesIO(_zip({"followed_tv_show.csv": "archived\n1\n"})))
    with pytest.raises(UnreadableImportError):
        imp._read_show_files()


def test_a_show_file_with_its_id_column_is_read():
    imp = tvtime_import._Import(None, 1, {})
    imp.zf = zipfile.ZipFile(io.BytesIO(_zip({"followed_tv_show.csv": "tv_show_id,archived\n1,0\n"})))
    imp._read_show_files()
    assert imp.followed == {"1": {"tv_show_id": "1", "archived": "0"}}


# --- 7. a failed row is an error, and only a same-title race is a race ------


class _Orig(Exception):
    def __init__(self, constraint: str):
        super().__init__("duplicate key")
        self.sqlstate = "23505"
        self.diag = SimpleNamespace(constraint_name=constraint)


def test_only_a_duplicate_on_the_user_title_key_is_the_same_title_race():
    assert tvtime_import._is_title_race(IntegrityError("INSERT", {}, _Orig("uq_user_title")))
    assert not tvtime_import._is_title_race(IntegrityError("INSERT", {}, _Orig("fk_library_user")))


def test_a_failed_row_outcome_is_an_error_not_a_skip():
    assert tvtime_import._FAILED == (None, False, False, True, False)


def test_an_account_deleted_mid_run_is_refused_with_its_message(alice):
    from renar_backend.database import SessionLocal
    from renar_backend.users.import_limits import ImportRefusedError
    from renar_backend.users.renar_import_run import require_account

    db = SessionLocal()
    try:
        with pytest.raises(ImportRefusedError, match="This account no longer exists."):
            require_account(db, 999_999)
        require_account(db, alice[0]["id"])
    finally:
        db.close()


# --- 8. rewatches over the import's limit are counted and logged -------------


class _FakeQuery:
    def __init__(self, first=None, count=0):
        self._first = first
        self._count = count

    def filter_by(self, **kwargs):
        return self

    def filter(self, *criteria):
        return self

    def count(self):
        return self._count

    def first(self):
        return self._first


class _FakeDb:
    def __init__(self):
        self.added = []

    def query(self, model):
        return _FakeQuery(first=object()) if model is tvtime_import.EpisodeWatch else _FakeQuery(count=0)

    def add(self, obj):
        self.added.append(obj)

    def add_all(self, objs):
        self.added.extend(objs)


def test_rewatches_past_the_import_limit_are_counted(monkeypatch):
    monkeypatch.setattr(tvtime_import, "MAX_IMPORT_REWATCHES", 2)
    summary = {"rewatches": 0, "rewatches_skipped": 0}
    rewatches = tvtime_import._RewatchImport(_FakeDb(), summary)
    rewatches._top_up((1, 1, 1), 5, {})
    assert summary["rewatches"] == 2
    assert summary["rewatches_skipped"] == 3
    assert rewatches.over_limit


# --- 9. a member of the wrong JSON type is counted, not silently emptied ----


def test_a_member_of_the_wrong_type_is_read_empty_and_counted():
    from renar_backend.users.renar_import import _member

    dropped: Counter[str] = Counter()
    assert _member({"library.json": b'{"a": 1}'}, "library.json", list, dropped=dropped) == []
    assert dropped == {"library.json of the wrong type": 1}
    assert _member({}, "library.json", list, dropped=dropped) == []
    assert dropped == {"library.json of the wrong type": 1}


# --- 10. season and episode numbers are bounded by the API's limits -------


def test_season_and_episode_numbers_take_the_api_bounds():
    assert season_number(1000) == 1000 and season_number(1001) is None
    assert episode_number(10_000) == 10_000 and episode_number(10_001) is None


def test_a_runtime_is_bounded_by_the_api_limit():
    assert runtime_minutes(100_000) == 100_000 and runtime_minutes(100_001) is None
    movie: dict = {"watched": False, "runtime": None, "year": None, "watched_at": None}
    tvtime_import._fold_movie_event(movie, {"runtime": str(7_000_000)})
    assert movie["runtime"] is None
    tvtime_import._fold_movie_event(movie, {"runtime": "3600"})
    assert movie["runtime"] == 60


# --- 11. one upload claim per user across every importer --------------------


def test_a_second_upload_for_a_claimed_user_is_refused_before_it_is_read(client, alice):
    user, headers = alice
    imports_router._claimed_users.add(user["id"])
    try:
        r = _post(client, headers, _zip({"user_tv_show_data.csv": "tv_show_id\n1\n"}), claimed_kind="renar")
        assert r.status_code == 409
    finally:
        imports_router._claimed_users.discard(user["id"])


def test_a_refused_upload_gives_the_claim_back(client, alice):
    user, headers = alice
    r = _post(client, headers, b"not an archive at all")
    assert r.status_code == 422
    assert user["id"] not in imports_router._claimed_users


def test_the_claim_is_taken_once_and_given_back_once():
    assert imports_router._claim_user(42) is True
    assert imports_router._claim_user(42) is False
    imports_router._release_user(42)
    assert imports_router._claim_user(42) is True
    imports_router._release_user(42)
    assert 42 not in imports_router._claimed_users


# --- 12. unbounded user text and database detail stay out of the log -------


def test_a_database_failure_is_logged_as_its_summary_without_the_detail(caplog):
    orig = _Orig("uq_user_title")
    orig.sqlstate = "22001"
    orig.args = ("value too long\nDETAIL: Key (username)=(someone@example.com) is too long",)
    error = DataError("INSERT", {}, orig)
    log = logging.getLogger("renar_backend.test_b2")
    with caplog.at_level(logging.WARNING, logger=log.name):
        import_jobs.log_failure(log, error, "Upsert failed for %s", "a title")
    text = "\n".join(record.getMessage() for record in caplog.records)
    assert "sqlstate 22001" in text
    assert "DETAIL" not in text and "someone@example.com" not in text


# --- 13. a TheTVDB id from a file is checked before any lookup --------------


@pytest.mark.parametrize("value", ["", "0", "12a", "１２", "9" * 11, "2147483648", "1/../2", None])
def test_an_id_that_is_not_a_series_id_is_not_looked_up(value):
    assert tvdb_store.series_id_text(value) is None


def test_a_series_id_within_bounds_is_kept():
    assert tvdb_store.series_id_text("1234") == "1234"
    assert tvdb_store.series_id_text("2147483647") == "2147483647"


def test_a_show_row_with_a_bad_id_is_skipped_without_a_lookup(monkeypatch):
    def no_lookup(tvdb_id, name):
        raise AssertionError("looked up")

    monkeypatch.setattr(tvtime_import, "_match_show", no_lookup)
    lookups = tvtime_import._ShowLookups({}, set(), {})
    result = tvtime_import._process_show(1, {"tv_show_id": "1/../2", "tv_show_name": "Name"}, lookups, existing_map={})
    assert result == ("", None, None, False, False, False, False)


# --- 14. the progress sync locks the entry it updates ----------------------


def test_the_progress_sync_locks_each_entry_it_updates(monkeypatch):
    calls = []

    class _Query:
        def filter(self, *args):
            return self

        def all(self):
            return ["watch"]

    class _Db:
        def query(self, model):
            return _Query()

        def get(self, model, item_id, **kwargs):
            calls.append(kwargs)
            return SimpleNamespace()

        def commit(self):
            pass

    monkeypatch.setattr(tvtime_import, "_sync_progress", lambda item, watches: None)
    imp = tvtime_import._Import(_Db(), 1, {})
    imp._sync_progress_for([7])
    assert calls == [{"with_for_update": True}]


# --- 15. only JSON true is a favourite --------------------------------------


@pytest.mark.parametrize("value", ["false", "true", 1, "yes", None])
def test_only_json_true_marks_a_favourite(value):
    entry = SimpleNamespace(is_favorite=False, rating=None, notes=None)
    renar_import_library._reconcile_library_entry(entry, {"is_favorite": value})
    assert entry.is_favorite is False


def test_json_true_marks_a_favourite():
    entry = SimpleNamespace(is_favorite=False, rating=None, notes=None)
    assert renar_import_library._reconcile_library_entry(entry, {"is_favorite": True}) is True
    assert entry.is_favorite is True


# --- 16. a reader that cannot run answers 503, not a server error ----------


def test_a_worker_that_exits_unexpectedly_answers_503(client, alice, monkeypatch):
    _, headers = alice

    def worker_gone(data):
        raise archive_reader.WorkerFailedError("the 7z worker failed (exit 99)")

    monkeypatch.setattr(imports_router, "_detect", worker_gone)
    r = _post(client, headers, b"whatever")
    assert r.status_code == 503
    assert r.json()["detail"] == "The import could not be started. Please try again shortly."


def test_a_worker_that_exits_unexpectedly_raises_its_own_error(monkeypatch):
    monkeypatch.setattr(
        archive_reader, "_run", lambda argv, data: SimpleNamespace(returncode=99, stdout=b"", stderr=b"")
    )
    with pytest.raises(archive_reader.WorkerFailedError):
        archive_reader._work(b"x", "holds", "profile.json")


# --- 17. a file too large to read is 413 on the refusal path too ----------


def test_a_file_too_large_to_read_is_413_on_the_refusal_path(client, alice, monkeypatch):
    _, headers = alice
    monkeypatch.setattr(renar_import, "detect", lambda data: True)

    def too_large(data, names):
        raise archive_reader.ImportTooLargeError

    monkeypatch.setattr(renar_import.archive_reader, "read", too_large)
    r = _post(client, headers, b"whatever")
    assert r.status_code == 413
    assert r.json()["detail"] == "This file is too large to import."


# --- 18. the CSV cell limit is not changed for the whole process -----------


def test_reading_a_long_cell_leaves_the_process_csv_limit_alone():
    default = csv.field_size_limit()
    text = "tv_show_id,comment\n1," + "c" * 200_000 + "\n"
    zf = zipfile.ZipFile(io.BytesIO(_zip({"show_comment.csv": text})))
    rows = tvtime_export.read_csv(zf, "show_comment.csv")
    assert len(rows[0]["comment"]) == 200_000
    assert csv.field_size_limit() == default


# --- 19. silent fallbacks are counted ---------------------------------------


def test_an_unknown_edition_source_is_counted_as_picked():
    dropped: Counter[str] = Counter()
    assert renar_import_books._source("nonsense", dropped) == renar_import_books.EditionSource.picked
    assert dropped == {"editions with an unknown source, kept as picked": 1}


def test_an_unknown_date_origin_is_counted_and_kept_without_one():
    dropped: Counter[str] = Counter()
    assert renar_import_watches._origin("nonsense", dropped) is None
    assert renar_import_watches._origin(None, dropped) is None
    assert dropped == {"watch events with an unknown date origin, kept without one": 1}


# --- 12 (again). the run-level failure keeps the traceback otherwise --------


def test_a_non_database_failure_keeps_its_traceback(caplog):
    log = logging.getLogger("renar_backend.test_b2_trace")
    with caplog.at_level(logging.ERROR, logger=log.name):
        try:
            raise ValueError("bad")
        except ValueError as exc:
            import_jobs.log_run_failure(log, "TV Time import", 3, error=exc)
    assert caplog.records[0].exc_info is not None
