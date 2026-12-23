#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/16 13:30:00.000000
Revised: 2026/12/23 15:00:43.666143

Runtime-tunable site settings backed by the `site_settings` singleton row.

The public surface is two callables:

- `get_site_settings(db)` — direct DB read; use this in request handlers that
  already hold a session (e.g. the register endpoint).  Creates the row with
  config-seeded defaults on the first call if it doesn't exist yet.

- `current()` — short-TTL in-process cache; use this in hot paths such as
  AbuseGuardMiddleware that run on every request and cannot take a DB hit each
  time.  Opens its own SessionLocal() the same way security.py does for strikes.

- `snapshot()` — the cached row (or defaults) without any database read; the
  event-loop code path (client_ip included). `keep_fresh()` runs from the app's
  lifespan and keeps it current whether or not AbuseGuardMiddleware is installed
  (that middleware is the only other caller of `current()` on the request path).

- `invalidate()` — zero the cache TTL so the next current() call re-reads from
  the database; called by the admin POST handler after committing a change.
"""

import asyncio
import logging
import time

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from .config import settings
from .database import SessionLocal
from .models import SiteSettings
from .negative_cache import failed_load_stamp

_log = logging.getLogger(__name__)

_CACHE_TTL = 5.0
_cached: SiteSettings | None = None
_cache_ts: float = 0.0


def _make_defaults() -> SiteSettings:
    """Transient SiteSettings seeded from config.py — used both as the initial
    DB row and as the emergency fallback when the table isn't reachable."""
    return SiteSettings(
        id=1,
        invite_only=False,
        registration_open=settings.registration_open,
        turnstile_enabled=settings.turnstile_enabled,
        turnstile_dev_hostnames=settings.turnstile_dev_hostnames,
        email_confirmation_enabled=True,
        premium_style_enabled=True,
        premium_verification_enabled=True,
        premium_background_enabled=True,
        premium_themes_enabled=True,
        premium_progress_style_enabled=True,
        premium_episode_label_enabled=True,
        premium_ranking_enabled=True,
        premium_badge_progress_enabled=True,
        premium_badge_showcase_enabled=True,
        auth_rate_limit_per_minute=settings.auth_rate_limit_per_minute,
        register_per_hour_per_ip=settings.register_per_hour_per_ip,
        username_check_per_minute=settings.username_check_per_minute,
        rate_limit_per_minute=settings.rate_limit_per_minute,
        flood_ban_per_minute=settings.flood_ban_per_minute,
        login_backoff_threshold=settings.login_backoff_threshold,
        login_backoff_account_threshold=settings.login_backoff_account_threshold,
        login_backoff_minutes=settings.login_backoff_minutes,
        probe_ban_threshold=settings.probe_ban_threshold,
        probe_window_minutes=settings.probe_window_minutes,
        ban_minutes=settings.ban_minutes,
        strike_ban_threshold=settings.strike_ban_threshold,
        trust_proxy_headers=settings.trust_proxy_headers,
        exempt_ips=settings.exempt_ips,
        tmdb_db_cache_hours=settings.tmdb_db_cache_hours,
        email_sender_address=settings.email_sender_address,
        email_sender_name=settings.email_sender_name,
        confirmation_code_ttl_minutes=settings.confirmation_code_ttl_minutes,
        email_confirmation_grace_days=settings.email_confirmation_grace_days,
        unconfirmed_account_cleanup_days=settings.unconfirmed_account_cleanup_days,
        username_cooldown_days=30,
        deletion_grace_days=30,
    )


def get_site_settings(db: Session) -> SiteSettings:
    """Read the singleton SiteSettings row, creating it with config defaults
    if it doesn't exist yet (upsert-on-read bootstrap). On a new database
    several requests can find it missing at once: the insert has its own
    savepoint, and the ones that lose read the winner's row."""
    row = db.get(SiteSettings, 1)
    if row is None:
        row = _make_defaults()
        try:
            with db.begin_nested():
                db.add(row)
        except IntegrityError:
            _log.info("site_settings row already created by a concurrent request")
            return db.get_one(SiteSettings, 1)
        db.commit()
        db.refresh(row)
    return row


def is_fresh() -> bool:
    """True while current() answers from memory. Event-loop code checks this
    first and calls current() in a thread when it would read the database."""
    return _cached is not None and time.time() - _cache_ts < _CACHE_TTL


def snapshot() -> SiteSettings:
    """The last loaded settings, never touching the database. Kept current by
    keep_fresh(); a request path that finds it stale calls current() in a
    thread first (see is_fresh)."""
    return _cached if _cached is not None else _make_defaults()


async def keep_fresh() -> None:
    """Refresh the snapshot forever, in a worker thread, so event-loop readers
    never wait on the database. Started by the app's lifespan, cancelled at
    shutdown. A failed load is logged by current() and retried on the next tick."""
    while True:
        await asyncio.to_thread(current)
        await asyncio.sleep(_CACHE_TTL / 2)


def current() -> SiteSettings:
    """Return site settings, refreshing from DB at most once every 5 seconds.

    Falls back to config.py defaults when the site_settings table doesn't
    exist yet (fresh checkout, migration not run) — same defensive pattern as
    security.py's _load_permabans. A failed load stamps a short negative
    cache (negative_cache.FAILURE_TTL), so a database that is down is retried
    at most once per second instead of on every request.
    """
    global _cached, _cache_ts
    now = time.time()
    if is_fresh():
        return _cached
    try:
        with SessionLocal() as db:
            row = get_site_settings(db)
            db.expunge(row)
            _cached = row
            _cache_ts = now
    except Exception:
        _log.exception("could not load site_settings; using config defaults")
        if _cached is None:
            _cached = _make_defaults()
        _cache_ts = failed_load_stamp(now, _CACHE_TTL)
    return _cached


def invalidate() -> None:
    """Force the next current() call to re-read from the database.

    Called by the admin settings POST handler immediately after committing a
    change, so the new values take effect without waiting out the TTL.
    """
    global _cache_ts
    _cache_ts = 0.0
