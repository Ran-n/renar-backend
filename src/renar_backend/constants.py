#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/12/23 13:25:45.217496

Shared numeric constants used in more than one module.

Kept here to avoid a circular import: db_triggers.py is imported by models.py,
which is imported by routers/stats.py, so db_triggers.py cannot import from
routers/stats.py.  Both db_triggers.py and routers/stats.py import from this
module instead.

Note: alembic/versions/a7c2e9f4b816_add_user_total_watch_minutes.py keeps its
own local copies of these values (_DEFAULT_FILM_RUNTIME / _DEFAULT_EPISODE_RUNTIME).
That migration's one-time backfill SQL must stay self-contained (independent of
live app code) for safe re-execution against historical schemas; do not change it.
"""

import re

# Fallback runtime when a title's runtime_minutes is NULL in the database.
# Mirrors COALESCE(runtime_minutes, N) in the Postgres trigger SQL built by
# db_triggers.py — both must always use the same value.
DEFAULT_FILM_RUNTIME: int = 110  # minutes
DEFAULT_EPISODE_RUNTIME: int = 40  # minutes

# TMDB `status` values for shows that will not air new episodes.
ENDED_STATUSES: tuple[str, ...] = ("Ended", "Canceled")

# Deepest a reply may sit under its root comment, whether posted
# (routers/comments.py) or imported (users/renar_import.py): a reply can
# target any ancestor reply, so nesting is otherwise unbounded, and a deep
# (or adversarially built) thread would blow up the thread's rendering.
MAX_REPLY_DEPTH: int = 8

# Longest comment, whether posted (schemas.CommentCreate) or imported.
COMMENT_TEXT_MAX: int = 2000

# Longest private note on a library entry, whether saved (schemas.LibraryEntryCreate/Update) or imported.
LIBRARY_NOTES_MAX: int = 10_000

# Longest review, whether posted (schemas.ReviewCreate) or imported.
REVIEW_TEXT_MAX: int = 10_000

# Longest link of a library entry, whether saved (schemas.LibraryEntryCreate/Update) or imported.
ENTRY_URL_MAX: int = 500

# Why a new username is refused, wherever one is chosen.
USERNAME_NO_AT: str = "Username must not contain @"
USERNAME_INVISIBLE: str = "Username must not contain invisible or control characters"
USERNAME_MIXED_SCRIPT: str = "Username must not mix alphabets, such as Latin with Cyrillic or Greek"
USERNAME_TAKEN: str = "Username already taken"
# What the admin panel and the server's commands accept as an e-mail address
# (an account's new address, the settings' sender address).
EMAIL_RE: re.Pattern[str] = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")
# A request ended by a database time limit (database.py, main.py): retrying is the cure.
SERVER_BUSY: str = "The server is busy, please try again"
# The book catalog down, timing out or failing (main.py's handler for OpenLibraryUnavailable).
OPENLIBRARY_UNAVAILABLE: str = "The book catalog is unavailable"
# The film catalog down, unconfigured or erroring (tmdb/tmdb_http.py): films and series.
FILM_CATALOG_UNAVAILABLE: str = "The film catalog is unavailable"
FILM_CATALOG_NOT_CONFIGURED: str = "The film catalog is not configured"
# Adaptation links down on a first look at a title (routers/catalog_books.py): "try later".
WIKIDATA_UNAVAILABLE: str = "Adaptations are unavailable right now"

# Platforms the in-app updater serves: one per Android ABI renar-frontend's
# launcher._ANDROID_ABIS builds. Installed apps ask for their own ABI.
APP_RELEASE_PLATFORMS: tuple[str, ...] = ("android-arm64-v8a", "android-armeabi-v7a", "android-x86_64")
# Upload cap per APK. Today's arm64 build is ~30 MB, so this leaves headroom.
APP_RELEASE_MAX_BYTES: int = 200 * 1024 * 1024

# The caller's clock on a watch: minutes east of UTC, from -840 to 840 (the widest
# offsets in use are UTC-12:00 and UTC+14:00). Shared by the X-UTC-Offset header
# (routers/_client_clock.py), GET /stats, GET /diary and the export/import, and
# the CHECK constraints on episode_watches and watch_events.
MAX_UTC_OFFSET_MINUTES: int = 14 * 60
