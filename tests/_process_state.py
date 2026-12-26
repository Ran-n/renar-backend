#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/24 19:16:43.488829
Revised: 2026/12/26 00:46:28.718547

What the server keeps in memory from one request to the next, forgotten between tests (conftest.py, _fresh_db).

The tables are conftest.py's: this module owns only the process's own caches, marks and counters. Imports stay inside
the functions, because renar_backend may load only after conftest.py has set the test environment.
"""


def _reset_outside_caches() -> None:
    """The image proxy's per-IP budgets, its count of the store and its remembered TMDB 404s; Open
    Library's cached answers and edition lists, and the cover proxy's budget
    and misses (items 73, 76); Wikidata's cached answers (item 75); Cloudflare
    Access's keys and when a fetch of them failed."""
    from renar_backend.openlibrary import openlibrary_api, openlibrary_http
    from renar_backend.routers import catalog_images
    from renar_backend.tmdb import tmdb_http, watch_providers
    from renar_backend.tvdb import tvdb_http
    from renar_backend.users import cf_access
    from renar_backend.wikidata import wikidata_http

    cf_access._keys_client.cache_clear()
    wikidata_http._cache.clear()
    tmdb_http._cache.clear()

    catalog_images._fetches.clear()
    catalog_images._missing.clear()
    catalog_images._stored.clear()
    catalog_images._room.clear()
    openlibrary_http._cache.clear()
    openlibrary_api._editions_cache.clear()
    watch_providers._cached = None
    tvdb_http._token = None
    tvdb_http._token_expiry = tvdb_http._login_failed_until = 0.0


def _reset_marks_by_id() -> None:
    """Open event streams, and marks of work going on and of recent attempts, kept in memory by account,
    decision or title id. Ids restart at 1 in every test, so one left behind
    would refuse the next test's own send, import or sign-in."""
    from renar_backend import events
    from renar_backend.moderation import decisions
    from renar_backend.routers import catalog_adaptations, imports
    from renar_backend.users import email_confirmation, login_challenge, renar_import, security, tvtime_import

    events._subscribers.clear()
    decisions._claims.clear()
    catalog_adaptations._refreshing.clear()
    imports._claimed_users.clear()
    renar_import._active_users.clear()
    tvtime_import._active_users.clear()
    email_confirmation._resend_attempts.clear()
    login_challenge._spent.clear()
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()


def _reset_once_per_process() -> None:
    """What the server says or does once and then remembers: warned proxies, the last notice run, strike clean-ups."""
    from renar_backend import legal_notices
    from renar_backend.users import proxy_networks, security

    proxy_networks._warned_peers.clear()
    legal_notices.last_outcome = None
    security._last_strike_cleanup = 0.0


def reset() -> None:
    """Forget what the previous test left in process memory: caches, live
    progress, bans and pairing codes keyed by ids the fresh schema reuses."""
    from renar_backend import site_settings, task_runs
    from renar_backend.routers import svc
    from renar_backend.users import export_queue, renar_import, tvtime_import

    task_runs._state_cache = None  # each test gets a fresh schema; don't leak a prior test's cache
    task_runs._state_cache_ts = 0.0
    site_settings._cache_ts = 0.0  # same: don't serve a cached row from the just-dropped schema
    # Every importer/exporter keeps LIVE progress in a process-global dict,
    # keyed by user_id, that survives independently of the DB (a server
    # restart shouldn't lose in-flight status just because a request happens
    # to land mid-drop_all). But the schema above just reset — and since ids
    # restart at 1 each test, the next test's alice reuses the same user_id a
    # PREVIOUS test's entry is still keyed under. Without this, a status
    # check the very next test would see a stale "still running"/"done" from
    # a completely unrelated earlier test.
    export_queue._progress.clear()
    renar_import._progress.clear()
    tvtime_import._progress.clear()
    svc._auth_failures.clear()
    _reset_outside_caches()
    _reset_marks_by_id()
    _reset_once_per_process()
    # Temp bans queued by a failed admin sign-in (users/security.py) wait in a
    # module-level dict for the next AbuseGuardMiddleware to pick up; a test
    # building its own guarded app would inherit an earlier test's ban. The
    # in-memory permaban set is process-wide too: a test that permabans
    # "testclient" would make the next guarded app answer 403 to everything.
    from renar_backend.users import security

    security._external_temp_bans.clear()
    from renar_backend.users import admin_devices

    admin_devices.reset()  # pairing codes and challenges live in memory
    security._permabanned.clear()
    security._permabans_loaded = False
    # A test that runs the app's lifespan ends with its shutdown, which stops
    # the 7z reader for the whole process; the next startup would allow it again.
    from renar_backend.users import archive_reader

    archive_reader.allow()
    # Requests counted by an earlier test and not written yet would land in this test's tables.
    from renar_backend.users import usage_counts

    usage_counts._pending.take()
    usage_counts._kept.clear()
