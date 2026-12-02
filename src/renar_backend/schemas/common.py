#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:51.572553
Revised: 2026/11/30 00:50:16.132249

Shared schema types and validators: free-text and username types, bounds constants and the bcrypt password cap.
"""

import re
from typing import Annotated

from pydantic import AfterValidator, StringConstraints

from ..constants import USERNAME_NO_AT

_HEX_COLOR_RE = re.compile(r"^#[0-9a-fA-F]{6}$")

# bcrypt (5.x) raises on inputs longer than 72 bytes instead of truncating
# silently.  This constant is the single authoritative cap used by the schema
# validator below and by the admin reset-password endpoint.
BCRYPT_MAX_PASSWORD_BYTES = 72

# Postgres INTEGER (int4) upper bound.  A Pydantic int field with no `le=`
# happily accepts values Postgres can't store (e.g. 2**31), which then reach
# the DB driver as an unhandled DataError/NumericValueOutOfRange (500) rather
# than a clean 422 — fuzz-discovered on RewatchCreate.season/episode.
PG_INT32_MAX = 2147483647

# Sane upper bounds for numbers a user types. Each is far above anything real
# (the longest-running shows have ~1,200 episodes over ~60 seasons) and fits
# the INTEGER column it is stored in, so a value past one is a typo or an
# abuse, refused with a clean 422 instead of being stored. Each bound holds
# one column, not a product: episodes x runtime can reach 10**10, so every
# SQL product of these columns is computed in BIGINT (routers/social.py).
MAX_SEASON_NUMBER = 1_000
MAX_EPISODE_NUMBER = 10_000
MAX_EPISODES_WATCHED = 100_000
MAX_TOTAL_EPISODES = 100_000
MAX_RUNTIME_MINUTES = 100_000  # about 69 days: no single title runs that long
# Float slack for CropBox's x + w <= 1 check: a picker's own arithmetic can
# land a hair past 1 on an edge it meant to touch.
CROP_EDGE_SLACK = 1e-9


def _password_fits_bcrypt(password: str) -> str:
    # Reject oversized passwords here so the client gets a 422, not a 500
    if len(password.encode()) > BCRYPT_MAX_PASSWORD_BYTES:
        raise ValueError("Password must be at most 72 bytes")
    return password


def _no_nul_bytes(value: str) -> str:
    # Postgres text columns reject NUL (0x00) outright — a value containing
    # one reaches the DB driver as an unhandled DataError (500) rather than
    # a clean 422.  This validator is the single authoritative guard; it is
    # wired into every free-text field that is written to or queried against
    # a Postgres text column, via the SafeStr annotated type below.
    if "\x00" in value:
        raise ValueError("must not contain NUL bytes")
    return value


# Annotated type for any free-text field that reaches Postgres.  Pydantic
# v2 runs AfterValidator only when the value is a str (not None), so
# `SafeStr | None` is safe — None values skip the check correctly.
SafeStr = Annotated[str, AfterValidator(_no_nul_bytes)]

# SafeStr with the surrounding whitespace removed before the length limits
# are checked, so a blank value fails min_length instead of being stored empty.
TrimmedStr = Annotated[str, StringConstraints(strip_whitespace=True), AfterValidator(_no_nul_bytes)]

# Where a shared Title's poster may live. It is shown to every user of that
# title, so a client can't point it at a server of its own.
_POSTER_HOSTS = ("https://image.tmdb.org/t/p/", "https://artworks.thetvdb.com/")


def _not_an_email(value: str) -> str:
    # Sign-in takes a username or an e-mail address in one field: a username
    # that can look like an address could shadow somebody else's. An older
    # username with "@" keeps working: a rename is checked where it happens
    # (routers/auth.py's _rename), since the app sends the unchanged name too.
    if "@" in value:
        raise ValueError(USERNAME_NO_AT)
    return value


Username = Annotated[SafeStr, AfterValidator(_not_an_email)]
