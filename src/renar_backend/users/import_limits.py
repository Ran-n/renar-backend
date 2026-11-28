#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:06.803666
Revised: 2026/11/25 15:23:15.892121

What an uploaded import file may hold. The bytes are the uploader's, not
ours: an archive of a few KB can unpack to terabytes, and one CSV cell can
ask for billions of rows.
"""

import io
import json
import logging
import zipfile
import zlib
from collections import Counter

from ..constants import COMMENT_TEXT_MAX

_log = logging.getLogger(__name__)

_ZIP_ENTRY_SIGNATURE = b"PK\x01\x02"

# The files an importer reads, unpacked and together, held in memory.
MAX_READ_BYTES = 64 * 1024 * 1024
# The whole archive, unpacked: skipping the rest of a 7z still unpacks it.
MAX_UNPACKED_BYTES = 512 * 1024 * 1024
# The entries an archive may list: each costs the parser hundreds of bytes, and
# an export has a few hundred at most, plus its owner's images.
MAX_ARCHIVE_ENTRIES = 50_000
# The cells kept of all the CSV files together, the commas of one file, and the
# values of one JSON file.
MAX_CSV_CELLS = 4_000_000
MAX_CSV_COMMAS = 6_000_000
MAX_JSON_VALUES = 2_000_000
# One cell's text, which takes far more memory than its bytes while it is read.
MAX_CELL_CHARS = 4 * 1024 * 1024
_PIECE_BYTES = 64 * 1024
_BOUNDED_COMPRESSION = {zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED}
# Rewatches of one episode, and those one import may add in all.
MAX_EPISODE_REWATCHES = 1000
MAX_IMPORT_REWATCHES = 100_000
# Season/episode numbers reach integer columns; no show comes near this.
MAX_EPISODE_NUMBER = 100_000
# What an id column holds, and a title's name column.
_MAX_ID = 2**31 - 1
TITLE_MAX = 300


class ImportRefusedError(ValueError):
    """The file is not one an import will read; the message is written for
    the uploader."""


class ImportTooLargeError(ImportRefusedError):
    """The file unpacks to more than an import may read."""

    def __init__(self) -> None:
        super().__init__("This file is too large to import.")


class RepeatedMemberError(ImportRefusedError):
    """The archive names one file twice: no exporter writes that, and which
    of the two is read (and how often it is unpacked) is up to the library."""

    def __init__(self) -> None:
        super().__init__("This file is damaged: it holds the same file twice.")


class UnreadableImportError(ImportRefusedError):
    """Not the kind of file it should be, or a damaged one."""

    def __init__(self) -> None:
        super().__init__("This file is damaged and can't be read.")


def open_zip(data: bytes) -> zipfile.ZipFile:
    """A zip whose members can be read in pieces without taking more than
    they say. zipfile has no cap of its own on entries, so they are counted
    first, and keeps to a member's size only when that is deflated or stored
    (and, deflated, only while it is asked for a bounded piece: `count_byte`)."""
    if data.count(_ZIP_ENTRY_SIGNATURE) > MAX_ARCHIVE_ENTRIES:
        raise ImportTooLargeError
    zf = zipfile.ZipFile(io.BytesIO(data))
    if any(entry.compress_type not in _BOUNDED_COMPRESSION for entry in zf.infolist()):
        raise UnreadableImportError
    return zf


def count_byte(zf: zipfile.ZipFile, entry: zipfile.ZipInfo, byte: bytes) -> int:
    try:
        with zf.open(entry) as member:
            return sum(piece.count(byte) for piece in iter(lambda: member.read(_PIECE_BYTES), b""))
    except (zipfile.BadZipFile, zlib.error, EOFError, RuntimeError) as exc:  # RuntimeError: it has a password
        _log.info("%s can't be unpacked: %s", entry.filename, exc)
        raise UnreadableImportError from None


def load_json(members: dict[str, bytes], name: str) -> dict | list:
    """The named file's JSON ({} without it), once it is known to hold a
    bounded number of values: each takes far more than its bytes."""
    raw = members.get(name)
    if raw is None:
        return {}
    require_within(sum(raw.count(mark) for mark in (b"{", b"[", b",")), MAX_JSON_VALUES)
    return json.loads(raw)


def require_unique(names: list[str]) -> None:
    if len(set(names)) < len(names):
        raise RepeatedMemberError


def require_within(size: int, limit: int) -> None:
    if size > limit:
        raise ImportTooLargeError


def whole_between(value: object, low: int, high: int) -> int | None:
    """A JSON number within bounds, None for anything else ("5" and True
    included: an export never writes a number as either)."""
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if low <= value <= high else None


def episode_number(value: object) -> int | None:
    """A season or episode number out of a file, None when it isn't one."""
    return whole_between(value, 0, MAX_EPISODE_NUMBER)


def number_cell(text: str | None) -> int | None:
    """A CSV cell holding a whole number, None when it holds anything else.
    str.isdigit() won't do: it accepts digits int() refuses."""
    try:
        return int(text or "")
    except ValueError:
        return None


def episode_cell(text: str | None) -> int | None:
    return episode_number(number_cell(text))


def valid_rating(value: object) -> int | None:
    """A rating as the API and the database accept it."""
    return whole_between(value, 1, 100)


def tmdb_id_value(value: object) -> int | None:
    return whole_between(value, 1, _MAX_ID)


def year_value(value: object) -> int | None:
    return whole_between(value, 1, 9999)


def plain_text(value: object) -> str:
    """Text the database can hold (no NUL), "" for anything that isn't text."""
    return value.replace("\x00", "").strip() if isinstance(value, str) else ""


def title_name(value: object) -> str:
    return plain_text(value)[:TITLE_MAX]


def log_dropped(user_id: int, what: str, dropped: Counter[str]) -> None:
    """Name what an import left out, counted: one line, not one per row."""
    if dropped:
        counts = ", ".join(f"{count} {kind}" for kind, count in dropped.items())
        _log.warning("import for user_id=%s left out of the %s: %s", user_id, what, counts)


def comment_text(value: object) -> str:
    """A comment as POST /comments would accept it (length, no NUL), "" for
    anything that isn't text."""
    return plain_text(value)[:COMMENT_TEXT_MAX]
