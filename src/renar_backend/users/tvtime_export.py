#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 15:23:17.705963
Revised: 2026/12/15 08:46:02.124386

Reading the files of a TV Time export (tvtime_import.py is what they mean).
Only the files and columns the importer uses are kept: each cell weighs far
more in memory than in the file, and the uploader decides how many there are.
"""

import csv
import io
import logging
import threading
import zipfile
from collections.abc import Iterator
from contextlib import contextmanager

from .import_limits import (
    MAX_CELL_CHARS,
    MAX_CSV_CELLS,
    MAX_CSV_COMMAS,
    MAX_READ_BYTES,
    UnreadableImportError,
    count_byte,
    open_zip,
    require_unique,
    require_within,
)
from .import_readers import bounded_repr

_log = logging.getLogger(__name__)

# The csv module refuses a cell over 128 KiB by default, and its limit is
# process-wide: a custom list of about a thousand titles, which TV Time writes
# into one cell, needs MAX_CELL_CHARS for the reads of this export alone (see
# _cell_limit).
_limit_lock = threading.Lock()

# A row's own weight, in cells.
_ROW_COST = 8

# Every file read_csv is asked for.
FILES = (
    "user_tv_show_data.csv",
    "followed_tv_show.csv",
    "user_show_special_status.csv",
    "tv_show_rate.csv",
    "tracking-prod-records-v2.csv",
    "tracking-prod-records.csv",
    "show_comment.csv",
    "episode_comment.csv",
    "comments-prod-comments.csv",
    "rewatched_episode.csv",
    "lists-prod-lists.csv",
)

# Every column the importer asks a row for, whatever its file.
COLUMNS = frozenset({
    "archived",
    "comment",
    "cpt",
    "created_at",
    "ep_no",
    "episode_number",
    "episode_season_number",
    "id",
    "is_favorited",
    "movie_name",
    "name",
    "objects",
    "parent_comment_id",
    "parent_uuid",
    "rating",
    "release_date",
    "runtime",
    "s_id",
    "s_key",
    "s_no",
    "status",
    "text",
    "tv_show_id",
    "tv_show_name",
    "type",
    "updated_at",
    "uuid",
})


@contextmanager
def _cell_limit() -> Iterator[None]:
    """The csv cell limit raised to MAX_CELL_CHARS for the reads inside, then
    put back as it was. Held under a lock, as the limit is shared by the whole
    process: no other read here runs with a limit another read set."""
    with _limit_lock:
        previous = csv.field_size_limit(MAX_CELL_CHARS)
        try:
            yield
        finally:
            csv.field_size_limit(previous)


def open_export(zip_bytes: bytes) -> zipfile.ZipFile:
    """The export, once the files read from it are known to unpack and to
    parse to a bounded size."""
    zf = open_zip(zip_bytes)
    require_unique(zf.namelist())
    read = [entry for entry in zf.infolist() if entry.filename.endswith(FILES)]
    require_within(sum(entry.file_size for entry in read), MAX_READ_BYTES)
    cells = 0
    with _cell_limit():
        for entry in read:
            require_within(count_byte(zf, entry, b","), MAX_CSV_COMMAS)  # one row can hold them all
            cells += sum(len(row) + _ROW_COST for row in _rows(zf, entry))
            require_within(cells, MAX_CSV_CELLS)
    return zf


def read_csv(zf: zipfile.ZipFile, name: str, required: tuple[str, ...] = ()) -> list[dict[str, str | None]]:
    """The rows of the file, [] for one the export doesn't have. A file that has
    rows but not every `required` column is damaged, and refused as such."""
    for entry in zf.infolist():
        if entry.filename.endswith(name):
            with _cell_limit():
                rows = list(_rows(zf, entry))
            if rows and not set(required) <= rows[0].keys():
                _log.info("%s has no %s column: the export is damaged", name, ", ".join(required))
                raise UnreadableImportError
            return rows
    return []


def _kept_cells(rows: Iterator[list[str]], kept: dict[str, int]) -> Iterator[dict[str, str | None]]:
    for row in rows:
        if row:
            yield {column: row[i] if i < len(row) else None for column, i in kept.items()}


def _rows(zf: zipfile.ZipFile, entry: zipfile.ZipInfo) -> Iterator[dict[str, str | None]]:
    """As csv.DictReader gives them (None for a cell the row ends before),
    with the known columns alone."""
    try:
        with io.TextIOWrapper(zf.open(entry), encoding="utf-8-sig", errors="replace", newline="") as text:
            rows = csv.reader(text)
            kept = {column: i for i, column in enumerate(next(rows, [])) if column in COLUMNS}
            yield from _kept_cells(rows, kept)
    except csv.Error as exc:
        _log.info("%s can't be parsed: %s", bounded_repr(entry.filename), type(exc).__name__)
        raise UnreadableImportError from None
