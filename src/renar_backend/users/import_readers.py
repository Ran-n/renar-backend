#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.641416
Revised: 2026/12/23 13:25:45.977810

Readers for the values an export file holds: dates (an exported moment is
always stored in UTC), the JSON shapes an importer walks (a hand-edited
file may hold any JSON), and bounded reprs for log lines, so a file's own
text never reaches the log whole.
"""

import reprlib
from datetime import UTC, datetime

# The most of a file's value one log line carries.
_LOG_CHARS = 200


def parse_iso(value: object) -> datetime | None:
    """An ISO 8601 date from a file, None when it is missing or not one."""
    if not value:
        return None
    try:
        return datetime.fromisoformat(value)
    except TypeError, ValueError:
        return None


def utc_stamp(value: object) -> datetime | None:
    """An exported date as an aware UTC moment (the same moment, converted);
    a date without a zone is taken as UTC. None when it is missing, unreadable,
    or converting it leaves the calendar (0001-01-01 at +01:00 is no year 0)."""
    when = parse_iso(value)
    if when is None:
        return None
    if when.tzinfo is None:
        return when.replace(tzinfo=UTC)
    try:
        return when.astimezone(UTC)
    except OverflowError:  # the zone moves the date past datetime's first or last day
        return None


def past_stamp(value: object) -> datetime | None:
    """An exported date of something that has happened, as utc_stamp reads it;
    None too for a moment still to come."""
    when = utc_stamp(value)
    return when if when is not None and when <= datetime.now(UTC) else None


def written_dates(row: dict) -> dict[str, datetime | None]:
    """When a row says it was made and last changed, None for a date it doesn't
    say (the column's own default, now, then applies)."""
    created = past_stamp(row.get("created_at"))
    return {"created_at": created, "updated_at": past_stamp(row.get("updated_at")) or created}


def json_objects(rows: object) -> list[dict]:
    """The entries of a JSON list as objects: an entry that isn't an object is
    replaced by an empty one, which every reader finds no usable value in and
    so drops (and counts) as it does any row without one. A value that isn't a
    list is an empty list; the caller counts a member of the wrong type."""
    return [row if isinstance(row, dict) else {} for row in rows] if isinstance(rows, list) else []


def bounded_repr(value: object) -> str:
    """A value's repr for a log line: containers and texts are cut short by
    reprlib before the line is capped, so a big value costs little to show."""
    return reprlib.Repr().repr(value)[:_LOG_CHARS]
