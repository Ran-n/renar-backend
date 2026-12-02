#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:58:18.729745
Revised: 2026/12/01 10:28:40.813074

The caller's clock, sent with a request as `X-UTC-Offset: <minutes east of
UTC>` (item 59). A watch stores it with its moment, so stats and the diary
can count a watch on the day it was made locally, not the UTC day.

A header and not a body field: five endpoints record watches. A missing or
invalid value means "unknown": the watch is recorded without an offset, and
an invalid value is logged at DEBUG. It never refuses a watch.
"""

import logging
from typing import Annotated

from fastapi import Header

from ..constants import MAX_UTC_OFFSET_MINUTES

_log = logging.getLogger(__name__)

MIN_UTC_OFFSET_MINUTES = -MAX_UTC_OFFSET_MINUTES
UTC_OFFSET_HEADER = "X-UTC-Offset"


def _parse_offset(raw: str) -> int | None:
    try:
        minutes = int(raw.strip())
    except ValueError:
        _log.debug("ignoring %s header that is not a whole number", UTC_OFFSET_HEADER)
        return None
    if not MIN_UTC_OFFSET_MINUTES <= minutes <= MAX_UTC_OFFSET_MINUTES:
        _log.debug("ignoring %s header outside -840..840: %s", UTC_OFFSET_HEADER, minutes)
        return None
    return minutes


def client_utc_offset(x_utc_offset: Annotated[str | None, Header()] = None) -> int | None:
    """The caller's offset from UTC in minutes, or None when unknown."""
    if x_utc_offset is None:
        return None
    return _parse_offset(x_utc_offset)
