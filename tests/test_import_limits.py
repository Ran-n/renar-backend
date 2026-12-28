#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.709970
Revised: 2026/12/28 19:16:33.064796

Uploaded imports are hostile input: archives that unpack to far more than
they weigh, damaged ones, cells asking for billions of rows, and values the
API would never accept.
"""

# File-size reason: one test module per area; splitting it by behaviour is tracked as B39.

import ast
import csv
import io
import json
import signal
import struct
import subprocess
import sys
import threading
import time
import tracemalloc
import zipfile
import zlib
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock

import py7zr
import pytest
from _waits import PATIENCE_S
from py7zr import archiveinfo
from test_imports import _build_zip, _episode_keys, _patch_tmdb, _watch_event_count

from renar_backend.constants import COMMENT_TEXT_MAX, LIBRARY_NOTES_MAX
from renar_backend.database import SessionLocal
from renar_backend.models import Comment, LibraryEntry, MediaType, Title, User, WatchStatus
from renar_backend.users import (
    archive_reader,
    archive_worker,
    export_format,
    import_limits,
    renar_import,
    renar_import_library,
    tvtime_export,
    tvtime_import,
)
from renar_backend.users.import_limits import comment_text, episode_cell, episode_number, load_json, notes_text


def _work(data: bytes, *command: str) -> tuple[int, bytes]:
    """The worker's exit code and output, run in this process."""
    out = io.BytesIO()
    return archive_worker.main([json.dumps(archive_reader.LIMITS), *command], io.BytesIO(data), out), out.getvalue()


def _export(**files) -> bytes:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        for name, content in {"manifest": export_format.manifest(), "profile": {}, **files}.items():
            archive.writestr(json.dumps(content), f"{name}.json")
    return buf.getvalue()


def _import(user_id: int, **files) -> dict:
    renar_import.run(user_id, _export(**files))
    return renar_import.progress(user_id)


def _run(user_id: int, zip_bytes: bytes) -> dict:
    """The TV Time import's summary, with the error it ended on (None)."""
    tvtime_import.run(user_id, zip_bytes)
    result = tvtime_import.progress(user_id)
    return {**(result["summary"] or {}), "error": result["error"]}


# ---------- archives ----------


@pytest.mark.parametrize("limit", ["read_bytes", "unpacked_bytes"])
def test_renar_export_unpacking_to_too_much_is_refused(client, alice, monkeypatch, limit):
    user, _ = alice
    monkeypatch.setitem(archive_reader.LIMITS, limit, 1_000)
    result = _import(user["id"], profile={"language": "es"}, library=[" " * 5_000])
    assert (result["finished"], result["error"]) == (True, "This file is too large to import.")
    with SessionLocal() as db:
        assert db.get(User, user["id"]).language == "en"  # nothing was read from it


def test_renar_import_unpacks_only_its_own_files(client, alice, monkeypatch):
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        archive.writestr("{}", "profile.json")
        archive.writestr("x" * 100, "images/a.jpg")
    assert archive_reader.read(buf.getvalue(), renar_import._MEMBERS) == {"profile.json": b"{}"}


def test_tvtime_export_unpacking_to_too_much_is_refused(client, alice, monkeypatch):
    user, _ = alice
    monkeypatch.setattr(tvtime_export, "MAX_READ_BYTES", 10)
    result = _run(user["id"], _build_zip(shows=[{"tv_show_id": "1", "tv_show_name": "Dark", "is_favorited": "0"}]))
    assert result["error"] == "This file is too large to import."


@pytest.mark.parametrize("error", [TypeError, EOFError, OverflowError])
def test_archive_the_7z_parser_trips_on_is_unreadable(monkeypatch, capsys, error):
    monkeypatch.setattr(py7zr, "SevenZipFile", MagicMock(side_effect=error("odd")))
    assert _work(b"7z", "holds", "profile.json") == (archive_worker.EXIT_UNREADABLE, b"")
    assert f"{error.__name__}: odd" in capsys.readouterr().err


def test_archive_the_zip_parser_trips_on_is_not_an_export(monkeypatch):
    monkeypatch.setattr(zipfile, "ZipFile", MagicMock(side_effect=NotImplementedError))
    assert tvtime_import.detect(b"PK") is False


def test_7z_naming_one_file_twice_is_refused(client, alice, monkeypatch):
    """Each copy is unpacked; the size check must not see only one of them."""
    user, _ = alice
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        for _ in range(2):
            archive.writestr(json.dumps({"language": "es"}), "profile.json")
    renar_import.run(user["id"], buf.getvalue())
    result = renar_import.progress(user["id"])
    assert result["error"] == "This file is damaged: it holds the same file twice."
    with SessionLocal() as db:
        assert db.get(User, user["id"]).language == "en"


def test_7z_size_limit_counts_every_entry(monkeypatch):
    monkeypatch.setitem(archive_reader.LIMITS, "unpacked_bytes", 150)
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        for name in ("profile.json", "images/a.jpg"):
            archive.writestr("x" * 100, name)
    with pytest.raises(import_limits.ImportTooLargeError):
        archive_reader.read(buf.getvalue(), renar_import._MEMBERS)


def test_zip_naming_one_file_twice_is_refused(client, alice):
    user, _ = alice
    content = io.BytesIO(_build_zip())
    with zipfile.ZipFile(content, "a") as zf, pytest.warns(UserWarning, match="Duplicate name"):
        zf.writestr("gdpr-data/tv_show_rate.csv", "tv_show_id,rating")
    assert _run(user["id"], content.getvalue())["error"] == "This file is damaged: it holds the same file twice."


def _7z_number(value: int) -> bytes:
    """A 7z UINT64, in its four-byte form."""
    return b"\xf0" + value.to_bytes(4, "little")


def _7z_listing(entries: int) -> bytes:
    """A 7z holding `entries` empty files, "profile.json" first."""
    names = b"\0" + "".join(f"{name}\0" for name in ["profile.json", *range(1, entries)]).encode("utf-16-le")
    empty = ((1 << entries) - 1 << -entries % 8).to_bytes((entries + 7) // 8)  # one bit each, left to right
    properties = b"\x11" + _7z_number(len(names)) + names + b"\x0e" + _7z_number(len(empty)) + empty
    header = b"\x01\x05" + _7z_number(entries) + properties + b"\0\0"
    start = struct.pack("<QQL", 0, len(header), zlib.crc32(header))
    return b"7z\xbc\xaf\x27\x1c\x00\x04" + struct.pack("<L", zlib.crc32(start)) + start + header


@pytest.mark.regression
def test_7z_listing_too_many_files_is_not_opened(caplog):
    """841 bytes could list a million empty files: 300 MB in memory."""
    limit = import_limits.MAX_ARCHIVE_ENTRIES
    assert renar_import.detect(_7z_listing(limit)) is True
    # the worker's own reason is logged at DEBUG only
    with caplog.at_level("DEBUG"), pytest.raises(import_limits.ImportRefusedError):
        renar_import.detect(_7z_listing(limit + 1))
    assert "numfiles value 50001 exceeds limit 50000" in caplog.text


@pytest.mark.regression
@pytest.mark.parametrize(("hard", "memory"), [(-1, 512 * 2**20), (2**40, 512 * 2**20), (2**20, 2**20)])
def test_reading_a_7z_is_bounded_in_memory_and_time(monkeypatch, seconds_for_a_7z, hard, memory):
    fake = SimpleNamespace(
        RLIMIT_AS="memory",
        RLIMIT_CPU="cpu",
        RLIM_INFINITY=-1,
        getrlimit=lambda what: (hard, hard),
        setrlimit=MagicMock(),
    )
    monkeypatch.setattr(archive_worker, "resource", fake)
    for cap in ("MAX_NUMFILES", "MAX_HEADER_SIZE"):
        monkeypatch.setattr(archiveinfo, cap, None)
    archive_worker.restrict(archive_reader.LIMITS | {"seconds": seconds_for_a_7z})
    assert [call.args for call in fake.setrlimit.call_args_list] == [("memory", (memory, memory)), ("cpu", (60, 60))]
    assert (archiveinfo.MAX_NUMFILES, archiveinfo.MAX_HEADER_SIZE) == (50_000, 2**24)
    monkeypatch.setattr(archive_worker, "resource", None)  # Windows
    archive_worker.restrict(archive_reader.LIMITS)


@pytest.fixture
def worker_code(monkeypatch):
    """Makes the worker a process that only exits, with the code given."""

    def use(source: str) -> None:
        own = archive_reader._workers.start
        monkeypatch.setattr(archive_reader._workers, "start", lambda argv: own([sys.executable, "-c", source]))

    return use


@pytest.mark.regression
@pytest.mark.parametrize("code", [-9, archive_worker.EXIT_TOO_LARGE])
def test_a_worker_ended_by_its_limits_refuses_the_upload(client, alice, monkeypatch, code):
    user, _ = alice
    ended = subprocess.CompletedProcess([], code, stdout=b"", stderr=b"")
    monkeypatch.setattr(archive_reader, "_run", lambda argv, data: ended)
    with pytest.raises(import_limits.ImportTooLargeError):
        renar_import.detect(_export())
    assert _import(user["id"])["error"] == "This file is too large to import."


@pytest.mark.regression
@pytest.mark.parametrize("sent", [signal.SIGTERM, signal.SIGINT])
def test_a_stop_of_the_server_is_not_the_uploads_fault(client, alice, monkeypatch, sent):
    user, _ = alice
    ended = subprocess.CompletedProcess([], -sent, stdout=b"", stderr=b"")
    monkeypatch.setattr(archive_reader, "_run", lambda argv, data: ended)
    with pytest.raises(archive_reader.ReaderStoppedError):
        renar_import.detect(_export())
    assert "too large" not in _import(user["id"])["error"]


@pytest.mark.regression
def test_a_worker_that_cannot_start_is_an_error(client, alice, worker_code, caplog):
    """Not the uploader's fault: it must not read as a bad file. Its reason is in the DEBUG log."""
    user, _ = alice
    worker_code("import sys; sys.exit('no py7zr')")
    with caplog.at_level("DEBUG"), pytest.raises(RuntimeError, match=r"the 7z worker failed \(exit 1\)"):
        renar_import.detect(_export())
    assert "no py7zr" in caplog.text
    assert _import(user["id"])["error"].startswith("Import failed due to an internal error.")


@pytest.mark.regression
def test_a_worker_that_takes_too_long_is_ended(client, alice, monkeypatch, worker_code):
    user, _ = alice
    monkeypatch.setitem(archive_reader.LIMITS, "seconds", 1)
    worker_code("import time; time.sleep(600)")
    started = time.monotonic()
    with pytest.raises(import_limits.ImportTooLargeError):
        renar_import.detect(_export())
    assert _import(user["id"])["error"] == "This file is too large to import."
    assert time.monotonic() - started < PATIENCE_S
    assert archive_reader._workers._running == set()


@pytest.mark.regression
def test_a_shutdown_waits_for_no_worker(monkeypatch, worker_code):
    worker_code("import time; time.sleep(60)")
    outcomes = []

    def upload():
        with pytest.raises(archive_reader.ReaderStoppedError):
            renar_import.detect(_export())
        outcomes.append("stopped")

    uploads = [threading.Thread(target=upload) for _ in range(3)]  # one runs, two wait
    try:
        for thread in uploads:
            thread.start()
        deadline = time.monotonic() + PATIENCE_S
        while not archive_reader._workers._running and time.monotonic() < deadline:
            time.sleep(0.05)
        time.sleep(1)  # time for a second one to start, were it allowed to
        assert len(archive_reader._workers._running) == 1  # the server has 1 GB, each may use 512 MiB
        archive_reader.stop()
        for thread in uploads:
            thread.join(PATIENCE_S)
        assert outcomes == ["stopped"] * 3
    finally:
        archive_reader.allow()


@pytest.mark.skipif(archive_worker.resource is None, reason="Windows has no such limit")
def test_a_worker_is_ended_at_its_memory_limit(monkeypatch):
    monkeypatch.setitem(archive_reader.LIMITS, "memory_bytes", 150_000_000)
    with pytest.raises(import_limits.ImportTooLargeError):
        archive_reader.read(_export(library=["x" * 90_000_000]), renar_import._MEMBERS)


class _Pipe:
    """Writing and nothing else, as stdout is to the worker."""

    def __init__(self):
        self.written = bytearray()

    def write(self, data):
        self.written += data
        return len(data)

    def flush(self):
        pass


@pytest.mark.regression
def test_the_output_is_written_in_one_pass_and_in_pieces():
    """It used to be built whole in memory and copied out, which the 512 MiB
    limit has no room for."""
    big = "x" * (3 * archive_worker._PIECE_BYTES)
    out = _Pipe()
    code = archive_worker.main(
        [json.dumps(archive_reader.LIMITS), "read", "profile.json", "library.json"],
        io.BytesIO(_export(library=big)),
        out,
    )
    assert code == archive_worker.EXIT_OK
    with zipfile.ZipFile(io.BytesIO(bytes(out.written))) as members:
        assert members.read("library.json") == json.dumps(big).encode()
        assert members.read("profile.json") == b"{}"


def test_a_worker_out_of_memory_says_too_large(monkeypatch):
    monkeypatch.setattr(py7zr, "SevenZipFile", MagicMock(side_effect=MemoryError))
    assert _work(b"", "holds", "profile.json") == (archive_worker.EXIT_TOO_LARGE, b"")


def test_the_worker_answers_by_exit_code(monkeypatch):
    content = _export()
    assert _work(content, "holds", "profile.json") == (archive_worker.EXIT_OK, b"")
    assert _work(content, "holds", "other.json") == (archive_worker.EXIT_MISSING, b"")
    code, out = _work(content, "read", "profile.json", "other.json")
    assert code == archive_worker.EXIT_OK
    with zipfile.ZipFile(io.BytesIO(out)) as members:
        assert {name: members.read(name) for name in members.namelist()} == {"profile.json": b"{}"}


@pytest.mark.regression
@pytest.mark.parametrize(
    ("sizes", "code"),
    [
        ({"a": 2**30, "b": -(2**30)}, archive_worker.EXIT_UNREADABLE),  # adds up to nothing
        ({"a": 2**30}, archive_worker.EXIT_TOO_LARGE),
        ({"profile.json": 2**28}, archive_worker.EXIT_TOO_LARGE),
    ],
)
def test_the_worker_refuses_sizes_before_unpacking(monkeypatch, sizes, code):
    archive = MagicMock()
    archive.__enter__.return_value.list.return_value = [
        SimpleNamespace(filename=name, uncompressed=size) for name, size in sizes.items()
    ]
    monkeypatch.setattr(py7zr, "SevenZipFile", lambda file: archive)
    assert _work(b"", "read", "profile.json") == (code, b"")
    archive.__enter__.return_value.extract.assert_not_called()


def test_the_worker_refuses_a_repeated_name():
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        for _ in range(2):
            archive.writestr("{}", "profile.json")
    assert _work(buf.getvalue(), "read", "profile.json") == (archive_worker.EXIT_REPEATED, b"")


def test_a_damaged_7z_is_unreadable(client, alice):
    damaged = _export()[:40]
    with pytest.raises(import_limits.UnreadableImportError):
        renar_import.detect(damaged)
    with pytest.raises(import_limits.UnreadableImportError):
        archive_reader.read(damaged, renar_import._MEMBERS)
    user, _ = alice
    renar_import.run(user["id"], damaged)
    assert renar_import.progress(user["id"])["error"] == "This file is damaged and can't be read."


def test_another_kind_of_file_starts_no_worker(monkeypatch):
    monkeypatch.setattr(archive_reader, "_run", MagicMock(side_effect=AssertionError))
    assert renar_import.detect(_build_zip()) is False


@pytest.mark.regression
def test_zip_listing_too_many_files_is_not_opened(client, alice, monkeypatch):
    user, _ = alice
    content = _build_zip()
    assert tvtime_import.detect(content) is True
    monkeypatch.setattr(import_limits, "MAX_ARCHIVE_ENTRIES", 2)
    with pytest.raises(import_limits.ImportTooLargeError):  # its own refusal, not "unrecognised"
        tvtime_import.detect(content)
    assert _run(user["id"], content)["error"] == "This file is too large to import."


@pytest.mark.regression
@pytest.mark.parametrize("method", [zipfile.ZIP_BZIP2, zipfile.ZIP_LZMA])
def test_zip_whose_sizes_zipfile_ignores_is_refused(client, alice, method):
    """561 bytes of bzip2 declaring 10 took 1 GB."""
    user, _ = alice
    content = io.BytesIO()
    with zipfile.ZipFile(content, "w", method) as zf:
        zf.writestr("gdpr-data/user_tv_show_data.csv", "a,b\n" * 1000)
    with pytest.raises(import_limits.UnreadableImportError):  # its own refusal, not "unrecognised"
        tvtime_import.detect(content.getvalue())
    assert _run(user["id"], content.getvalue())["error"] == "This file is damaged and can't be read."


def _zip(text: str) -> bytes:
    content = io.BytesIO()
    with zipfile.ZipFile(content, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("gdpr-data/user_tv_show_data.csv", text)
    return content.getvalue()


@pytest.mark.regression
@pytest.mark.parametrize(
    "text",
    [
        "a\n" * 300,  # short rows: each is a dict all the same
        "id,uuid,name,type\n" + "x\n" * 100,  # each takes every known column
        "," * 1_001,  # one row, refused before it is read
    ],
)
def test_csv_of_too_many_cells_is_refused(client, alice, monkeypatch, text):
    user, _ = alice
    monkeypatch.setattr(tvtime_export, "MAX_CSV_CELLS", 1_000)
    monkeypatch.setattr(tvtime_export, "MAX_CSV_COMMAS", 1_000)
    assert _run(user["id"], _zip(text))["error"] == "This file is too large to import."


@pytest.mark.regression
def test_a_file_larger_than_it_says_is_never_unpacked_whole(client, alice):
    """510 KB of deflate declaring 10 bytes took 1 GB: zipfile trims to the
    declared size after unpacking."""
    user, _ = alice
    content = _zip("a,b\n" * 25_000_000)  # 100 MB
    forged = content.replace((100_000_000).to_bytes(4, "little"), (10).to_bytes(4, "little"))
    assert forged != content
    tracemalloc.start()
    try:
        assert _run(user["id"], forged)["error"] == "This file is damaged and can't be read."
        assert tracemalloc.get_traced_memory()[1] < 20_000_000
    finally:
        tracemalloc.stop()


@pytest.mark.regression
def test_a_csv_cell_too_long_is_refused(client, alice, monkeypatch):
    user, _ = alice
    monkeypatch.setattr(tvtime_export, "MAX_CELL_CHARS", 1_000)
    assert _run(user["id"], _zip("x" * 1_001))["error"] == "This file is damaged and can't be read."
    assert csv.field_size_limit() == 131_072  # the process-wide csv limit is left as it was


def test_only_the_known_columns_are_kept():
    text = "id,secret,name\n1,x,One\n\n2\n3,y,Three,extra\n"
    assert tvtime_export.read_csv(zipfile.ZipFile(io.BytesIO(_zip(text))), "user_tv_show_data.csv") == [
        {"id": "1", "name": "One"},
        {"id": "2", "name": None},
        {"id": "3", "name": "Three"},
    ]


@pytest.mark.regression
def test_a_repeated_column_is_read_once():
    """6 million of one column took every row minutes."""
    wide = _zip("id," * 200_000 + "id\n" + "x\n" * 2_000 + "," * 200_000 + "last\n")
    started = time.process_time()  # not the clock: other programs' load isn't this code's
    rows = tvtime_export.read_csv(zipfile.ZipFile(io.BytesIO(wide)), "user_tv_show_data.csv")
    assert rows == [{"id": None}] * 2_000 + [{"id": "last"}]
    assert time.process_time() - started < 20  # 400 million steps took minutes


def test_every_column_the_importer_asks_for_is_kept():
    """A column read but not kept would be missing from every import."""
    tree = ast.parse(Path(tvtime_import.__file__).read_text(encoding="utf-8"))
    asked = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Subscript):
            rows, key = node.value, node.slice
        elif isinstance(node, ast.Call) and ast.unparse(node.func).endswith(".get"):
            rows, key = node.func.value, node.args[0]
        else:
            continue
        if ast.unparse(rows) in {"row", "row or {}", "r", "ev", "f"} and isinstance(key, ast.Constant):
            asked.add(key.value)
    assert asked == tvtime_export.COLUMNS


@pytest.mark.regression
@pytest.mark.parametrize("text", [b"[" + b"{}," * 400 + b"{}]", b"[" * 1_001])
def test_json_of_too_many_values_is_refused(monkeypatch, text):
    monkeypatch.setattr(import_limits, "MAX_JSON_VALUES", 1_000 if text.startswith(b"[[") else 800)
    with pytest.raises(import_limits.ImportTooLargeError):
        load_json({"library.json": text}, "library.json")


def test_json_within_bounds_is_read():
    assert load_json({"library.json": b"[{}, 1]"}, "library.json") == [{}, 1]
    assert load_json({}, "library.json") == {}


# ---------- values ----------


@pytest.mark.parametrize(
    ("value", "expected"),
    [(3, 3), (0, 0), (None, None), ("4", None), (4.5, None), (True, None), (-1, None), (2**40, None)],
)
def test_episode_number(value, expected):
    assert episode_number(value) == expected


@pytest.mark.parametrize(
    ("cell", "expected"),
    [("4", 4), ("0", 0), ("-1", None), ("\u00b2", None), ("", None), (None, None), ("9" * 12, None)],
)
def test_episode_cell(cell, expected):
    assert episode_cell(cell) == expected


def test_comment_text_is_what_the_api_would_accept():
    assert comment_text(5) == ""
    assert comment_text(" a\x00b ") == "ab"
    assert len(comment_text("x" * 5_000)) == COMMENT_TEXT_MAX


def test_notes_text_is_what_the_api_would_accept():
    assert notes_text(5) == ""
    assert notes_text(" a\x00b ") == "ab"
    assert len(notes_text("x" * (LIBRARY_NOTES_MAX + 1))) == LIBRARY_NOTES_MAX


def test_profile_values_the_api_would_refuse_are_skipped(client, alice):
    from test_export import _set_premium

    user, headers = alice
    _set_premium(user["id"])  # the colors are premium: only their values are under test here
    result = _import(
        user["id"],
        profile={
            "language": "es",
            "theme": "no-such-theme",
            "ring_color": "javascri",
            "status_colors": {"watching": 5},
            "countdown_colors": {"urgent": "#ffffff", "soon": None},
        },
    )
    assert result["error"] is None
    me = client.get("/auth/me", headers=headers)
    assert me.status_code == 200
    body = me.json()
    assert (body["language"], body["theme"], body["ring_color"]) == ("es", "gruvbox", None)
    assert (body["status_colors"], body["countdown_colors"]) == (None, {"urgent": "#ffffff"})


def test_imported_comment_is_capped_like_a_posted_one(client, alice):
    user, _ = alice
    root = {"id": 1, "parent_id": None, "source": "films", "title": "Heat", "ref": None}
    reply = {"id": 2, "parent_id": 1, "text": "y" * 5_000}
    assert _import(user["id"], comments=[{**root, "text": "x" * 5_000}, reply])["error"] is None
    with SessionLocal() as db:
        assert {len(text) for (text,) in db.query(Comment.text)} == {COMMENT_TEXT_MAX}


def test_comment_posted_twice_does_not_break_the_import(client, alice):
    user, headers = alice
    for _ in range(2):
        root = client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "wow"}, headers=headers)
        for _ in range(2):
            client.post(
                "/comments",
                json={"media_type": "film", "title": "Heat", "text": "yes", "parent_id": root.json()["id"]},
                headers=headers,
            ).raise_for_status()
    comments = [
        {"id": 1, "parent_id": None, "source": "films", "title": "Heat", "ref": None, "text": "wow"},
        {"id": 2, "parent_id": 1, "text": "yes"},
    ]
    result = _import(user["id"], comments=comments)
    assert (result["error"], result["summary"]["comments"]) == (None, 0)


@pytest.mark.parametrize("value", [0, -5, 101, "80", True, 2**40])
def test_rating_the_database_refuses_is_dropped_and_logged(client, alice, caplog, value):
    user, _ = alice
    rows = [
        {
            **_film("Heat", 949, value),
            "source": "series",
            "episode_watches": [{"season": 1, "episode": 1, "rating": value}],
        }
    ]
    assert _import(user["id"], library=rows)["error"] is None
    assert _entries(user["id"]) == [(949, None)]
    assert f"user_id={user['id']} left out of the library: 2 ratings outside 1-100" in caplog.text


@pytest.mark.parametrize(
    "row",
    [
        {"title": 5, "ref": "949"},
        {"title": "He\x00at", "ref": str(2**40), "year": "x", "notes": ["no"]},
        {"title": "x" * 5_000, "episode_watches": "no", "season_ratings": {"season": 1}},
        {"title": "Heat", "episode_watches": [5, {"season": 1, "episode": 1, "watched_at": 7}], "notes": "a\x00b"},
    ],
)
def test_values_of_the_wrong_kind_do_not_end_the_import(client, alice, row):
    user, _ = alice
    result = _import(user["id"], library=[{"source": "films", "status": "completed", **row}])
    assert (result["error"], result["summary"]["library_entries"]) == (None, 1)


def test_unusable_comments_are_skipped_and_logged(client, alice, caplog):
    user, _ = alice
    root = {"id": 1, "parent_id": None, "source": "series", "title": "Dark", "text": "x"}
    comments = [
        "junk",
        {**root, "source": "opera"},
        {**root, "season": 2**40, "episode": 1},
        root,
        {"id": 2, "parent_id": 1, "text": "  "},
        {"id": 3, "parent_id": 99, "text": "orphan"},
    ]
    result = _import(user["id"], comments=comments)
    assert (result["error"], result["summary"]["comments"]) == (None, 1)
    assert result["summary"]["comments_skipped"] == 5
    for kind in (
        "2 comments without",
        "1 comments with an id that isn't a number or text",
        "1 replies without text",
        "1 replies to a comment outside",
    ):
        assert kind in caplog.text


def test_follows_and_blocks_no_row_may_hold_are_skipped_and_logged(client, alice, bob, caplog):
    user, other = alice[0], bob[0]
    social = {
        "following": [other["username"], other["username"], user["username"], {"a": 1}, "no\x00body"],
        "blocked_users": ["junk", {"username": user["username"]}],
    }
    result = _import(user["id"], social=social)
    assert (result["error"], result["summary"]["follows"], result["summary"]["follows_skipped"]) == (None, 1, 4)
    assert result["summary"]["blocks"] == 0
    assert "left out of the follows: 3 " in caplog.text
    assert "left out of the block list: 2 " in caplog.text


def test_following_that_is_not_a_list_is_ignored(client, alice):
    user, _ = alice
    assert _import(user["id"], social={"following": "bob"})["error"] is None


@pytest.mark.parametrize(
    ("cell", "expected"),
    [("5", 100), ("1", 20), ("7", 70), ("99", 100), ("0", None), ("-3", None), ("\u00b2", None), ("", None)],
)
def test_tvtime_show_rating(client, alice, monkeypatch, cell, expected):
    user, headers = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {})})
    shows = [{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}]
    rates = [{"tv_show_id": "100", "rating": cell}]
    assert _run(user["id"], _build_zip(shows=shows, rates=rates))["error"] is None
    assert [m["rating"] for m in client.get("/media", headers=headers).json()] == [expected]


def test_a_special_does_not_complete_a_show(client, alice, monkeypatch):
    user, headers = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {"total_episodes": 2})})
    shows = [{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}]
    events = [{"s_id": "100", "s_no": s, "ep_no": "1", "created_at": "2026-01-01 00:00:00"} for s in ("0", "1")]
    assert _run(user["id"], _build_zip(shows=shows, episode_events=events))["error"] is None
    item = client.get("/media", headers=headers).json()[0]
    assert (item["status"], item["episodes_watched"]) == ("watching", 2)

    watches = [{"season": 0, "episode": 2}]
    _import(user["id"], library=[{**_film("Dark", 555), "source": "series", "episode_watches": watches}])
    item = client.get("/media", headers=headers).json()[0]
    assert (item["status"], item["episodes_watched"]) == ("watching", 3)

    watches = [{"season": 1, "episode": 2}]
    _import(user["id"], library=[{**_film("Dark", 555), "source": "series", "episode_watches": watches}])
    assert client.get("/media", headers=headers).json()[0]["status"] == "completed"


# ---------- which entry a row belongs to ----------


def _entries(user_id: int) -> list[tuple[int | None, int | None]]:
    with SessionLocal() as db:
        rows = db.query(Title.tmdb_id, LibraryEntry.rating).join(LibraryEntry, LibraryEntry.title_id == Title.id)
        return sorted(rows.filter(LibraryEntry.user_id == user_id).all(), key=str)


def _film(title: str, tmdb_id: int | None, rating: int | None = None) -> dict:
    ref = None if tmdb_id is None else str(tmdb_id)
    return {"source": "films", "status": "completed", "title": title, "ref": ref, "rating": rating}


def test_same_named_titles_with_different_ids_stay_apart(client, alice):
    user, _ = alice
    _import(user["id"], library=[_film("Dune", 438631)])
    assert _import(user["id"], library=[_film("Dune", 841, 60)])["summary"]["library_entries"] == 1
    assert _entries(user["id"]) == [(438631, None), (841, 60)]


def test_name_still_finds_an_unmatched_entry_and_one_for_an_unmatched_row(client, alice):
    user, _ = alice
    _import(user["id"], library=[_film("Heat", None), _film("Dune", 438631)])
    summary = _import(user["id"], library=[_film("Heat", 949, 70), _film("Dune", None, 80)])["summary"]
    assert (summary["library_entries"], summary["library_updated"]) == (0, 2)
    assert {rating for _, rating in _entries(user["id"])} == {70, 80}


@pytest.mark.parametrize("row", ["not a row", {"title": "Heat"}, {"source": "films", "status": "nope"}])
def test_malformed_library_row_is_skipped(client, alice, row):
    user, _ = alice
    result = _import(user["id"], library=[row, _film("Heat", 949)])
    assert (result["error"], result["summary"]["library_skipped"]) == (None, 1)


# ---------- rewatches ----------


def _rewatch(show: str, cpt: str, episode: str = "1") -> dict:
    return {
        "episode_id": "1",
        "cpt": cpt,
        "created_at": "2026-01-01 00:00:00",
        "updated_at": "",
        "tv_show_name": show,
        "episode_season_number": "1",
        "episode_number": episode,
    }


@pytest.fixture
def dark(client, alice, monkeypatch):
    """A tracked show two TV Time shows resolve to, and a way to import
    rewatches of it: returns (entry id, import function)."""
    user, headers = alice
    body = {"media_type": "tv_show", "title": "Dark", "tmdb_id": 555}
    show = client.post("/media", json=body, headers=headers).json()
    match = ({"id": 555, "name": "Dark"}, {})
    _patch_tmdb(monkeypatch, show_matches={"100": match, "200": match})
    shows = [
        {"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"},
        {"tv_show_id": "200", "tv_show_name": "Dark (dup)", "is_favorited": "0"},
    ]
    return show["id"], lambda rows: _run(user["id"], _build_zip(shows=shows, rewatches=rows))


def test_one_row_cannot_ask_for_billions_of_rewatches(dark):
    item_id, run = dark
    assert run([_rewatch("Dark", "2000000000")])["error"] is None
    assert _watch_event_count(item_id, 1, 1) == import_limits.MAX_EPISODE_REWATCHES


def test_many_rows_cannot_either(dark, monkeypatch):
    item_id, run = dark
    monkeypatch.setattr(tvtime_import, "MAX_IMPORT_REWATCHES", 5)
    summary = run([_rewatch("Dark", "4"), _rewatch("Dark", "4", "2"), _rewatch("Dark", "4", "3")])
    assert summary["rewatches"] == 5
    assert [_watch_event_count(item_id, 1, n) for n in (1, 2, 3)] == [4, 1, 0]


def test_two_rows_naming_one_episode_count_once(dark):
    item_id, run = dark
    summary = run([_rewatch("Dark", "2"), _rewatch("Dark (dup)", "3")])
    assert (summary["error"], _episode_keys(item_id), _watch_event_count(item_id, 1, 1)) == (None, {(1, 1)}, 3)


@pytest.mark.parametrize(
    ("cpt", "episode"), [("x", "1"), ("-2", "1"), ("0", "1"), ("2", "99999999999"), ("2", "x"), ("", "1")]
)
def test_unusable_rewatch_row_is_skipped(dark, cpt, episode):
    _, run = dark
    summary = run([_rewatch("Dark", cpt, episode)])
    assert (summary["error"], summary["rewatches_skipped"]) == (None, 1)


def test_unstorable_episode_number_in_the_history_is_skipped(client, alice, monkeypatch, caplog):
    user, _ = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {})})
    events = [
        {"s_id": "100", "s_no": "1", "ep_no": number, "created_at": "2026-01-01 00:00:00"}
        for number in ("99999999999", "2")
    ]
    shows = [{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}]
    summary = _run(user["id"], _build_zip(shows=shows, episode_events=events))
    assert (summary["error"], summary["episodes"]) == (None, 1)
    assert "left out of the watch history: 1 " in caplog.text


def test_list_longer_than_the_csv_default_cell_limit_imports(client, alice, monkeypatch):
    user, _ = alice
    _patch_tmdb(monkeypatch)
    objects = (
        "[" + " ".join("map[created_at:1.6e+09 id:0 type:other uuid:" + "a" * 100 + "]" for _ in range(1000)) + "]"
    )
    row = {"s_key": "k", "type": "list", "name": "Huge", "objects": objects, "created_at": "2026-01-01 00:00:00"}
    summary = _run(user["id"], _build_zip(lists=[row]))
    assert (summary["error"], summary["lists"]) == (None, 1)


def test_library_index_prefers_the_id_over_the_name():
    db = MagicMock()
    db.query.return_value.join.return_value.filter.return_value = [
        (1, Title(media_type=MediaType.film, title="Dune", title_key=None, tmdb_id=438631)),
        (2, Title(media_type=MediaType.film, title="Dune", title_key=None, tmdb_id=841)),
    ]
    index = renar_import_library._LibraryIndex(db, 1)
    assert index.find(MediaType.film, 438631, "Dune") == 1
    assert index.find(MediaType.film, 7, "Dune") is None
    assert index.find(MediaType.film, None, " dune ") == 2
    assert renar_import_library._row_kind({"source": "films", "status": "completed"})[1] is WatchStatus.completed


def test_a_worker_failure_keeps_the_names_inside_the_archive_out_of_info_logs(monkeypatch, caplog):
    """py7zr's stderr names the files in a user's archive: the INFO log and the
    error carry none of it; DEBUG keeps it for the operator."""
    import logging
    import subprocess

    import pytest

    secret = b"my-private-diary.txt"
    monkeypatch.setattr(archive_reader, "_run", lambda argv, data: subprocess.CompletedProcess(argv, 9, b"", secret))
    with (
        caplog.at_level(logging.DEBUG, logger=archive_reader.__name__),
        pytest.raises(RuntimeError, match=r"the 7z worker failed \(exit 9\)") as exc,
    ):
        archive_reader.read(b"7z-bytes", ("profile.json",))
    info = [record.getMessage() for record in caplog.records if record.levelno == logging.INFO]
    assert info and not any("my-private-diary" in message for message in info)
    assert "my-private-diary" not in str(exc.value)
    assert "my-private-diary" in caplog.text
