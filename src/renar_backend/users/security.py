#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.282446
Revised: 2026/12/25 19:50:20.876186

In-app defenses against the scanner/bot traffic a publicly exposed server
attracts, tuned so that legitimate users are never banned:

- Honeypot paths (/.env, /wp-login.php, ...) that no real client ever
  requests: one hit = permanent ban, except for a browser sent there by
  another site's page.
- Probe detection: only requests for paths that match NO registered route
  count (a real client hitting a 404 on an existing endpoint — deleted
  item, stale link — never counts).
- Rate limiting is throttle-first: exceeding the soft limit answers 429
  until the window clears; only a flood far above it earns a ban. Many
  users share one IP (offices, mobile CGNAT), so bans are a last resort.
- Login protection is per (account, IP) and refuses only there, so one
  office's shared address is never locked out by someone else's guessing; the
  account-wide layer only slows wrong passwords (see reserve_password_attempt),
  so one griefer can't lock an owner out from elsewhere.

Rate-limit windows (hits/auth_hits/probe_hits) are in-memory and reset on
restart by design — that's fine, a scanner just re-earns its ban within
seconds. But the ban escalation itself (offense count + any active
temporary ban) is backed by the `strikes` table (one small row per
offending IP, upserted in place — never one row per request) so a restart
doesn't grant amnesty. If you scale to multiple workers/instances, the
in-memory rate-limit windows would need to move to Redis too.

When deployed behind a reverse proxy or CDN, set TRUST_PROXY_HEADERS=true
so the real client IP is read from X-Forwarded-For: its rightmost entry, the
one appended by your proxy. That header is believed only from a trusted
proxy (Cloudflare's ranges or loopback, users/proxy_networks.py); from any
other peer it is ignored, and an entry that isn't an IP address falls back
to the peer. Without the setting every request would appear to come from the
proxy and one bad actor could get the proxy IP throttled.
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import logging
import threading
import time
from collections import defaultdict, deque
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta

import anyio
import blake3
import jwt
from fastapi import HTTPException
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session
from starlette.middleware.base import BaseHTTPMiddleware
from starlette.requests import Request
from starlette.responses import JSONResponse, PlainTextResponse, Response
from starlette.routing import Match

from .. import site_settings, task_runs
from ..config import settings
from ..database import SessionLocal, is_unique_violation
from ..models import BannedIP, Strike, utcnow
from .proxy_networks import is_trusted_proxy, note_untrusted_forwarding, parse_forwarded_client
from .username_key import username_key

_log = logging.getLogger(__name__)

_MINUTE = 60.0
_HOUR = 3600.0

# The signup's live username check: limited on its own (_username_check_refusal).
_USERNAME_CHECK_PATH = "/auth/username-available"

# Endpoints where each request is a credential or confirmation-code guess
# (and costs a bcrypt check).
_AUTH_PATHS = frozenset({
    "/auth/login",
    "/auth/login/code",
    "/auth/authenticator/confirm",
    "/auth/authenticator/recovery-codes",
    "/auth/authenticator/disable",
    "/auth/register",
    "/auth/confirm-email",
    "/auth/confirm-email-session",
    "/auth/resend-confirmation",
    "/auth/change-unconfirmed-email",
    "/auth/change_password",
    "/auth/account-deletion",
})
# High-frequency infrastructure endpoints (load balancer health checks)
# that must never eat into a client's budget, and the browser's automatic
# favicon fetch.
_UNCOUNTED_PATHS = ("/health", "/robots.txt", "/favicon.ico")

# Paths only vulnerability scanners request. A hit means a PERMANENT ban,
# persisted to the database (lifted only via the admin panel). The app must
# never grow a real route that collides with these.
HONEYPOT_PATHS = frozenset({
    "/.env",
    "/.env.local",
    "/.env.production",
    "/.aws/credentials",
    "/.git/config",
    "/id_rsa",
    "/config.php",
    "/xmlrpc.php",
    "/wp-login.php",
    "/server-status",
    "/mcp",
    "/jsonrpc",
})
HONEYPOT_PREFIXES = (
    "/wp-admin",
    "/wp-content",
    "/wp-includes",
    "/phpmyadmin",
    "/cgi-bin/",
    "/vendor/",
    "/.git/",
    "/internal/",  # bait advertised in robots.txt; nothing real lives here
)

# Well-behaved crawlers respect this and go away (it's an API, there is
# nothing to index). Scanners that fetch robots.txt hunting for "hidden"
# paths and then request /internal/ walk straight into the honeypot.
_ROBOTS_TXT = "User-agent: *\nDisallow: /internal/\nDisallow: /\n"


# BannedIP.reason / Strike.reason column length.
_REASON_MAX = 255


def _storable_reason(reason: str) -> str:
    """`reason` fitted to its column. It can carry a scanner's request path,
    and one Postgres refuses (too long, a NUL byte) would make the ban itself
    fail to persist: a way to dodge the escalation."""
    return reason.replace("\x00", "")[:_REASON_MAX]


def _is_cross_site(request: Request) -> bool:
    """True when a browser says another site made it send this request. Any
    page can embed <img src=".../.env">, so such a request says nothing about
    the visitor whose IP it comes from."""
    return request.headers.get("sec-fetch-site", "").lower() == "cross-site"


def admin_root() -> str:
    """ADMIN_PATH without a trailing slash, which `.env` may carry."""
    return settings.admin_path.rstrip("/") or "/admin"


def is_admin_path(path: str) -> bool:
    return path == admin_root() or path.startswith(f"{admin_root()}/")


def _is_honeypot(path: str) -> bool:
    if path in HONEYPOT_PATHS or path.startswith(HONEYPOT_PREFIXES):
        return True
    # When the real admin panel is renamed via ADMIN_PATH, the default
    # /admin location becomes bait too — scanners hammer it constantly.
    if admin_root() != "/admin":
        return path == "/admin" or path.startswith("/admin/")
    return False


# ---------------------------------------------------------------------------
# Permanent bans, persisted in the banned_ips table so they survive
# restarts. Kept mirrored in an in-memory set for per-request checks; the
# admin panel (/admin/bans, wherever ADMIN_PATH puts it) can lift them.
# ---------------------------------------------------------------------------

_permabanned: set[str] = set()
_permabans_loaded = False


def _load_permabans() -> None:
    global _permabans_loaded
    try:
        with SessionLocal() as db:
            _permabanned.update(ip for (ip,) in db.query(BannedIP.ip))
        _permabans_loaded = True
    except Exception:  # e.g. migrations not run yet — retry on next request
        _log.exception("could not load banned_ips; will retry")


def permaban(ip: str, reason: str) -> None:
    reason = _storable_reason(reason)
    _permabanned.add(ip)  # effective immediately even if the DB write fails
    try:
        _persist_permaban(ip, reason)
    except Exception:
        _log.exception("could not persist permaban for %s (in-memory ban still active)", ip)
        raise
    _log.warning("PERMABANNED %s: %s", ip, reason)


def permaban_in_memory_at_least(ip: str, reason: str) -> None:
    """permaban for a request that must still get its normal answer (a
    scanner's bait or strike): a failed database write is logged by permaban,
    with its traceback, and the in-memory ban stands, so it isn't raised again
    into the request as a 500 that would tell the scanner something."""
    try:
        permaban(ip, reason)
    except Exception:  # permaban logged it; the in-memory ban holds
        return


def _persist_permaban(ip: str, reason: str) -> None:
    with SessionLocal() as db:
        _insert_banned_ip(db, ip, reason)
        db.commit()


def _insert_banned_ip(db: Session, ip: str, reason: str) -> None:
    try:
        with db.begin_nested():
            db.add(BannedIP(ip=ip, reason=reason))
    except IntegrityError as exc:
        if not is_unique_violation(exc, "ix_banned_ips_ip"):
            raise
        # a concurrent call already persisted the row; the in-memory set is authoritative
        _log.info("ban of %s was already stored by a concurrent request", ip)


def lift_permaban(ip: str) -> None:
    """In-memory half of an unban; the caller removes the DB row."""
    _permabanned.discard(ip)


# Temp bans decided outside the middleware (the admin login's strike), picked
# up by AbuseGuardMiddleware on its next request so they apply at once rather
# than only after the persisted strike is reloaded on restart.
_external_temp_bans: dict[str, float] = {}


def note_temp_ban(ip: str, until: float) -> None:
    _external_temp_bans[ip] = max(until, _external_temp_bans.get(ip, 0.0))


# ---------------------------------------------------------------------------
# Repeat-offender strikes, persisted so escalation survives a restart. One
# row per IP (upserted), never one row per offense — bounded by the number
# of distinct offenders, not by request volume.
# ---------------------------------------------------------------------------

_last_strike_cleanup = 0.0


def _escalate(strike: Strike, reason: str, now_dt: datetime) -> None:
    """Count one more offense on an existing strike row. A day with no new
    offense forgives the streak (count resets to 1). last_offense_at is a
    timestamptz column, so it always comes back timezone-aware."""
    strike.count = 1 if now_dt - strike.last_offense_at > timedelta(hours=24) else strike.count + 1
    strike.reason = reason
    strike.last_offense_at = now_dt


def strike_and_maybe_ban(ip: str, reason: str) -> tuple[int, float | None]:
    """Record an offense for `ip`, returning (strike count, temp-ban-until).

    A day with no new offense forgives the streak (count resets to 1).
    `until` is a `time.time()`-comparable epoch, or None once the caller
    should permaban instead of temp-banning (count hit the threshold).

    Public: also called from routers/svc.py so the frontend's own guard can
    record a strike (e.g. a flood ban) through the same persisted escalation
    used here, instead of duplicating the logic.
    """
    reason = _storable_reason(reason)
    now_dt = datetime.now(UTC)
    try:
        with SessionLocal() as db:
            strike = _locked_strike(db, ip, reason, now_dt=now_dt)
            if strike is None:
                return 1, time.time() + site_settings.current().ban_minutes * _MINUTE
            return _record_strike(db, strike, now_dt)
    except Exception:
        _log.exception("could not persist strike for %s (falling back to a single-offense ban)", ip)
        return 1, time.time() + site_settings.current().ban_minutes * _MINUTE


def _locked_strike(db: Session, ip: str, reason: str, *, now_dt: datetime) -> Strike | None:
    """The IP's strike row, locked and with this offense counted. None when a
    racing insert left no row to find (logged)."""
    # with_for_update() serialises concurrent offenses from the same IP:
    # two simultaneous ban triggers both read the row, the second waits
    # until the first commits, then reads the already-incremented count.
    strike = db.query(Strike).filter(Strike.ip == ip).with_for_update().first()
    if strike is not None:
        _escalate(strike, reason, now_dt)
        return strike
    try:
        with db.begin_nested():
            strike = Strike(ip=ip, count=1, reason=reason, last_offense_at=now_dt)
            db.add(strike)
        return strike
    except IntegrityError:
        # Another request raced us to the first INSERT; re-read with lock.
        strike = db.query(Strike).filter(Strike.ip == ip).with_for_update().first()
        if strike is None:
            _log.error("strike for %s neither insertable nor findable after race", ip)
            return None
        _escalate(strike, reason, now_dt)
        return strike


def _record_strike(db: Session, strike: Strike, now_dt: datetime) -> tuple[int, float | None]:
    count = strike.count
    ss = site_settings.current()
    if count >= ss.strike_ban_threshold:
        strike.banned_until = None
        db.commit()
        return count, None
    duration = min(ss.ban_minutes * 2 ** (count - 1), 24 * 60)  # escalates, cap 24h
    strike.banned_until = now_dt + timedelta(minutes=duration)
    db.commit()
    return count, time.time() + duration * _MINUTE


def load_active_temp_bans() -> dict[str, float]:
    """Rebuild in-memory `banned_until` from the DB on startup.

    Public: also called from routers/svc.py so the frontend can preload the
    same active temp bans (not just permabans) on its own startup.
    """
    now_dt = datetime.now(UTC)
    result: dict[str, float] = {}
    try:
        with SessionLocal() as db:
            rows = db.query(Strike.ip, Strike.banned_until).filter(Strike.banned_until.isnot(None)).all()
        for ip, banned_until in rows:
            if banned_until.tzinfo is None:
                banned_until = banned_until.replace(tzinfo=UTC)
            if banned_until > now_dt:
                result[ip] = time.time() + (banned_until - now_dt).total_seconds()
    except Exception:
        _log.exception("could not load active strikes; temp bans will re-accumulate")
    return result


def _cleanup_old_strikes(now: float) -> None:
    """Drop strike rows nobody has touched in 30 days, at most once per the
    admin-configurable interval (task_runs, default 60 minutes)."""
    global _last_strike_cleanup
    if not task_runs.is_enabled("strike_cleanup"):
        return
    interval_seconds = task_runs.get_interval_minutes("strike_cleanup") * _MINUTE
    if now - _last_strike_cleanup < interval_seconds:
        return
    _last_strike_cleanup = now
    started = utcnow()
    cutoff = datetime.now(UTC) - timedelta(days=30)
    try:
        with SessionLocal() as db:
            deleted = db.query(Strike).filter(Strike.last_offense_at < cutoff).delete(synchronize_session=False)
            db.commit()
        task_runs.record_run("strike_cleanup", started, "ok", detail=f"{deleted} strikes dropped")
    except Exception:
        _log.exception("could not clean up old strikes")
        task_runs.record_run("strike_cleanup", started, "error", detail="cleanup failed, see server logs")


# ---------------------------------------------------------------------------
# Per-account login backoff (used by the /auth/login endpoint, not the
# middleware — only the endpoint knows the username and the outcome).
# Two layers:
#   - per (account, ip): refuses a single source guessing one account, while
#     the account owner on another IP is unaffected.
#   - per account across all IPs, with a much higher ceiling. On a password
#     step it only slows a wrong password (note_login_failure), so distributed
#     credential stuffing is slowed without letting one griefer lock a victim
#     out. On a guess at a secret already proven (an authenticator code,
#     change_password) it refuses, since nothing typed by a stranger reaches it.
# What is counted against is either what somebody typed (a string, whether or
# not an account answers to it) or one thing about one existing account (a
# purpose and its id): a tuple, which nothing typed can produce, and which a
# rename or another account's similar name doesn't touch. What was typed is
# kept as a hash, so its length never decides how much memory a count takes.
# ---------------------------------------------------------------------------

type Subject = str | tuple[str, int | str]

# Longer than any stored username or address with room for pasted spaces: no
# account answers to a longer name, so nothing folds it or looks it up.
TYPED_NAME_MAX = 1000

_login_failures_by_key: dict[tuple[Subject, str], deque[float]] = defaultdict(deque)
_login_failures_by_account: dict[Subject, deque[float]] = defaultdict(deque)
# Endpoints run in threads: pruning and reading one deque must not interleave.
_failures_lock = threading.Lock()


def authenticator_code_subject(user_id: int) -> Subject:
    """The budget of one account's authenticator codes: the code step of the
    app's sign-in and of the panel's, and every code typed while signed in.
    One budget, since they all guess at one secret."""
    return ("authenticator-code", user_id)


def admin_password_subject(username: str) -> Subject:
    """The budget of the admin sign-in's password step for one typed username
    (folded like the sign-in's lookup, by username_key), whether or not it
    exists, so the answer doesn't tell which names are accounts."""
    return ("admin-password", _typed_digest(username))


def _typed_digest(name: str) -> str:
    """A typed name as the budgets keep it. Every spelling that opens the same
    account shares one budget: the username lookup ignores case, spaces and
    look-alike letters. A name past TYPED_NAME_MAX opens none and is hashed as typed."""
    key = username_key(name) if len(name) <= TYPED_NAME_MAX else name
    return blake3.blake3(key.encode(errors="surrogatepass")).hexdigest()


def _subject_key(subject: Subject) -> Subject:
    return ("typed", _typed_digest(subject)) if isinstance(subject, str) else subject


@dataclass(frozen=True)
class Guess:
    """One guess counted against both budgets: what refund_guess takes back.
    ``stamp`` is the time it was counted, None while the guard is off (nothing
    was counted then)."""

    subject: Subject
    ip: str
    stamp: float | None


def _reserve(subject: Subject, ip: str, *, account_refuses: bool) -> tuple[int, float | None]:
    """Count one attempt against both budgets, or refuse it. Returns (0, the
    time counted) when the attempt is admitted, else (the seconds to wait,
    None).

    The attempt is counted here, before the password is checked, and the check
    and the count happen in one critical section: concurrent requests can't all
    pass the budget before any of them is counted. A refused attempt counts
    nothing. A success refunds the attempts (note_login_success). The account-
    wide budget refuses only when `account_refuses` (a guess at a secret the
    caller has already been proven to hold, see reserve_guess); for a password
    step it only counts, so a correct password is never refused by it.
    """
    if not settings.abuse_guard_enabled:
        return 0, None
    now = time.time()
    ss = site_settings.current()
    window = ss.login_backoff_minutes * _MINUTE
    key = _subject_key(subject)
    with _failures_lock:
        per_ip = _login_failures_by_key[key, ip]
        per_account = _login_failures_by_account[key]
        _prune(per_ip, now - window)
        _prune(per_account, now - window)
        for dq, limit, refuses in (
            (per_ip, ss.login_backoff_threshold, True),
            (per_account, ss.login_backoff_account_threshold, account_refuses),
        ):
            if refuses and len(dq) >= limit:
                return int(dq[0] + window - now) + 1, None
        per_ip.append(now)
        per_account.append(now)
    return 0, now


def _raise_if_refused(retry_after: int) -> None:
    if retry_after:
        raise HTTPException(
            status_code=429,
            detail="Too many failed sign-in attempts. Please try again later.",
            headers={"Retry-After": str(retry_after)},
        )


def reserve_password_attempt(subject: Subject, ip: str) -> bool:
    """Count one password attempt; False when this (subject, IP) is out of budget,
    and the caller refuses without checking the password. The account-wide count
    never refuses here (see note_login_failure for what it does)."""
    return _reserve(subject, ip, account_refuses=False)[0] == 0


def _guess(subject: Subject, ip: str, stamp: float | None) -> Guess:
    return Guess(subject=_subject_key(subject), ip=ip, stamp=stamp)


def reserve_guess(subject: Subject, ip: str) -> Guess | None:
    """Count one guess at a secret whose holder has already been proven (an
    authenticator code, change_password): both budgets refuse. The Guess is
    what refund_guess takes back; None when out of budget."""
    retry_after, stamp = _reserve(subject, ip, account_refuses=True)
    return _guess(subject, ip, stamp) if retry_after == 0 else None


def refund_guess(guess: Guess) -> None:
    """Give back the guess reserve_guess (or check_guess_allowed) counted, for a
    code that was right but already used: typing it proves the secret, so it
    costs nothing. Removes that guess's own entry, not the newest one, which may
    belong to a concurrent request. Earlier wrong guesses stay counted (unlike
    note_login_success)."""
    if guess.stamp is None:
        return
    with _failures_lock:
        for dq in (
            _login_failures_by_key.get((guess.subject, guess.ip)),
            _login_failures_by_account.get(guess.subject),
        ):
            if dq is not None and guess.stamp in dq:
                dq.remove(guess.stamp)


def check_password_attempt_allowed(subject: Subject, ip: str) -> None:
    """Count one password attempt, or raise 429 (Retry-After) when this
    (subject, IP) is out of budget."""
    _raise_if_refused(_reserve(subject, ip, account_refuses=False)[0])


def check_guess_allowed(subject: Subject, ip: str) -> Guess:
    """Count one guess, or raise 429 when either budget is spent. Returns the
    Guess for refund_guess."""
    retry_after, stamp = _reserve(subject, ip, account_refuses=True)
    _raise_if_refused(retry_after)
    return _guess(subject, ip, stamp)


# How long a wrong password waits once its name is over the account-wide budget.
# Only a delay: the answer is the same wrong-password 401, and a right password
# still signs in. Tests set it to 0.
_ACCOUNT_CEILING_PENALTY_SECONDS = 1.0
# How many penalty waits may run at once in this process. Each one parks a server
# thread (never a database connection, see note_login_failure); past this many the
# wrong password is answered at once, without the delay.
_MAX_PENALTY_WAITS = 4
_penalty_waits = threading.BoundedSemaphore(_MAX_PENALTY_WAITS)


def _over_account_ceiling(subject: Subject) -> bool:
    ss = site_settings.current()
    window = ss.login_backoff_minutes * _MINUTE
    with _failures_lock:
        per_account = _login_failures_by_account.get(_subject_key(subject))
        if per_account is None:
            return False
        _prune(per_account, time.time() - window)
        return len(per_account) >= ss.login_backoff_account_threshold


def note_login_failure(subject: Subject, db: Session) -> None:
    """Answer a wrong password for a typed name (a password step), or a wrong
    code at a proven secret (sign_in.require_code, sign_in.finish_set_up). Once
    the name is over its account-wide budget,
    the answer waits _ACCOUNT_CEILING_PENALTY_SECONDS, so a guesser spread over
    many addresses is slowed. The wait depends only on what was typed, which is
    counted whether or not an account answers to it, so it tells nothing about
    which names are accounts.

    The wait holds no connection: ``db`` is rolled back first, which returns its
    connection to the pool. Callers only reach this on a failed password, after
    which they write nothing. At most _MAX_PENALTY_WAITS waits run at once; past
    that the caller's 401 comes back at once, without the wait."""
    if not settings.abuse_guard_enabled:
        return
    if not _over_account_ceiling(subject):
        return
    if not _penalty_waits.acquire(blocking=False):
        _log.warning("all sign-in penalty waits are in use: answering a wrong password without the delay")
        return
    try:
        db.rollback()
        _log.warning("account-wide sign-in budget spent: answering a wrong password after a delay")
        time.sleep(_ACCOUNT_CEILING_PENALTY_SECONDS)
    finally:
        _penalty_waits.release()


def note_login_success(subject: Subject, ip: str) -> None:
    key = _subject_key(subject)
    with _failures_lock:
        _login_failures_by_key.pop((key, ip), None)
        _login_failures_by_account.pop(key, None)


def reset_login_backoff(subject: Subject) -> None:
    """Clear all recorded failures of this subject, across every IP (admin action)."""
    key = _subject_key(subject)
    with _failures_lock:
        _login_failures_by_account.pop(key, None)
        for entry in [entry for entry in _login_failures_by_key if entry[0] == key]:
            _login_failures_by_key.pop(entry, None)


# ---------------------------------------------------------------------------
# Middleware
# ---------------------------------------------------------------------------


def _prune(dq: deque[float], cutoff: float) -> None:
    while dq and dq[0] < cutoff:
        dq.popleft()


def _note_hit(dq: deque[float], now: float, window: float) -> int:
    """Record one hit at `now`; returns how many fall inside the window."""
    _prune(dq, now - window)
    dq.append(now)
    return len(dq)


def client_ip(request: Request) -> str:
    """The caller's address. X-Forwarded-For counts only when the proxy
    headers are trusted AND the request came from a trusted proxy
    (proxy_networks.py): a client reaching the origin directly can write
    anything there. An entry that isn't an IP address falls back to the peer."""
    peer = request.client.host if request.client else "unknown"
    forwarded = request.headers.get("x-forwarded-for")
    if not forwarded or not site_settings.snapshot().trust_proxy_headers:
        return peer
    if not is_trusted_proxy(peer):
        note_untrusted_forwarding(peer)
        return peer
    client = parse_forwarded_client(forwarded)
    if client is None:
        _log.warning("X-Forwarded-For from trusted proxy %s is not an IP address; using the proxy's address", peer)
        return peer
    return client


def request_scheme(request: Request) -> str:
    """The scheme the browser used: "https" or "http". Behind a trusted proxy
    that terminates TLS, the proxy's X-Forwarded-Proto (its rightmost entry,
    like client_ip's X-Forwarded-For) is believed under the same rule; otherwise
    the scheme the server got. Origin checks and the cookies' Secure flag use it,
    so a proxied https site isn't refused as a cross-origin one."""
    scheme = request.url.scheme
    forwarded = request.headers.get("x-forwarded-proto")
    if not forwarded or not site_settings.snapshot().trust_proxy_headers:
        return scheme
    peer = request.client.host if request.client else "unknown"
    if not is_trusted_proxy(peer):
        return scheme
    proto = forwarded.rsplit(",", 1)[-1].strip().lower()
    return proto if proto in ("http", "https") else scheme


def _has_valid_token(request: Request) -> bool:
    """A cryptographically valid session token — unforgeable, so its holder
    is a real (identifiable) user, never an anonymous scanner."""
    header = request.headers.get("authorization", "")
    if not header.lower().startswith("bearer "):
        return False
    try:
        jwt.decode(header[7:], settings.secret_key, algorithms=["HS256"])
        return True
    except jwt.PyJWTError as exc:
        _log.debug("bearer token not valid for the scanner check: %s", type(exc).__name__)
        return False


def _matches_no_route(request: Request) -> bool:
    """True if the path doesn't belong to any registered route (a probe)."""
    for route in request.app.routes:
        match, _ = route.matches(request.scope)
        if match != Match.NONE:
            return False
    return True


def _too_many(retry_after: int = 60) -> JSONResponse:
    return JSONResponse(
        {"detail": "Too many requests"},
        status_code=429,
        headers={"Retry-After": str(retry_after)},
    )


class AbuseGuardMiddleware(BaseHTTPMiddleware):
    def __init__(self, app):
        super().__init__(app)
        self.banned_until: dict[str, float] = {}
        self._banning: set[str] = set()
        self._temp_bans_loaded = False
        self._last_cleanup_check = 0.0
        self.hits: dict[str, deque[float]] = defaultdict(deque)
        self.auth_hits: dict[str, deque[float]] = defaultdict(deque)
        self.register_hits: dict[str, deque[float]] = defaultdict(deque)
        self.username_check_hits: dict[str, deque[float]] = defaultdict(deque)
        self.probe_hits: dict[str, deque[float]] = defaultdict(deque)

    async def _ban(self, ip: str, reason: str) -> None:
        """Strike `ip`, then temp-ban or permaban it. The database work runs
        in a thread; the in-memory state is only touched on the event loop.
        The requests of one flood arrive together: one of them strikes, or a
        first offense would count as many and end in a permaban."""
        if ip in self._banning or ip in self.banned_until or ip in _permabanned:
            return
        self._banning.add(ip)
        try:
            await self._strike(ip, reason)
        finally:
            self._banning.discard(ip)

    async def _strike(self, ip: str, reason: str) -> None:
        count, until = await anyio.to_thread.run_sync(strike_and_maybe_ban, ip, reason)
        if until is None:
            await anyio.to_thread.run_sync(permaban_in_memory_at_least, ip, f"{count} repeated offenses: {reason}")
            return
        self.banned_until[ip] = until
        _log.warning("BANNED %s until %d (offense #%d): %s", ip, until, count, reason)

    def _sweep(self, now: float) -> None:
        """Keep tracking dicts bounded under sustained scanning."""
        ss = site_settings.snapshot()
        for tracker, window in (
            (self.hits, _MINUTE),
            (self.auth_hits, _MINUTE),
            (self.username_check_hits, _MINUTE),
            (self.register_hits, _HOUR),
            (self.probe_hits, ss.probe_window_minutes * _MINUTE),
            (_login_failures_by_key, ss.login_backoff_minutes * _MINUTE),
            (_login_failures_by_account, ss.login_backoff_minutes * _MINUTE),
        ):
            if len(tracker) > 10_000:
                self._forget_idle(tracker, window, now)
        for ip in [ip for ip, until in self.banned_until.items() if until < now]:
            del self.banned_until[ip]

    async def _housekeeping(self, now: float) -> None:
        self._sweep(now)
        if now - self._last_cleanup_check >= _MINUTE:
            self._last_cleanup_check = now
            await anyio.to_thread.run_sync(_cleanup_old_strikes, now)

    async def _load_bans(self) -> None:
        """First requests only: the bans a restart must not forget."""
        if not _permabans_loaded:
            await anyio.to_thread.run_sync(_load_permabans)
        if not self._temp_bans_loaded:
            self.banned_until.update(await anyio.to_thread.run_sync(load_active_temp_bans))
            self._temp_bans_loaded = True
        while _external_temp_bans:
            banned_ip, banned_until = _external_temp_bans.popitem()
            self.banned_until[banned_ip] = max(banned_until, self.banned_until.get(banned_ip, 0.0))

    def _banned_response(self, ip: str, now: float) -> Response | None:
        if ip in _permabanned:
            return JSONResponse({"detail": "Forbidden"}, status_code=403)
        until = self.banned_until.get(ip)
        if until is None:
            return None
        if now < until:
            return _too_many(retry_after=int(until - now) + 1)
        del self.banned_until[ip]
        return None

    @staticmethod
    def _forget_idle(tracker: dict, window: float, now: float) -> None:
        # The login trackers are written by endpoint threads under _failures_lock: a key
        # popped without it could take an attempt appended meanwhile, uncounted, with it.
        with _failures_lock:
            for key in [k for k, dq in list(tracker.items()) if max(tuple(dq), default=0.0) < now - window]:
                tracker.pop(key, None)

    async def _bait_response(self, request: Request, ip: str) -> Response | None:
        path = request.url.path
        if path == "/robots.txt":
            return PlainTextResponse(_ROBOTS_TXT)
        if not _is_honeypot(path):
            return None
        if _is_cross_site(request):
            # Neither banned nor counted: another site's page can make its visitors'
            # browsers request any number of these (an <img> per path), so counting
            # them would let any page ban its visitors. A scanner that sends this
            # header skips the trap, and still meets the throttle and the flood ban.
            _log.info("honeypot hit embedded by another site, %s not banned: %s", ip, path)
        else:
            await anyio.to_thread.run_sync(permaban_in_memory_at_least, ip, f"honeypot hit: {path}")
        # look like any other missing path; don't reveal the trap
        return JSONResponse({"detail": "Not Found"}, status_code=404)

    async def _rate_limited(self, ip: str, now: float) -> bool:
        """The per-minute ceiling every counted path shares; a flood far
        above it also earns a ban."""
        ss = site_settings.snapshot()
        hits = _note_hit(self.hits[ip], now, _MINUTE)
        if hits > ss.flood_ban_per_minute:
            await self._ban(ip, f"flood: >{ss.flood_ban_per_minute} req/min")
            return True
        # over the soft limit: throttle, never ban — this can be a busy
        # office or CGNAT pool, not necessarily an attack
        return hits > ss.rate_limit_per_minute

    async def _throttle_response(self, request: Request, ip: str, now: float) -> Response | None:
        path = request.url.path
        ss = site_settings.snapshot()
        if path not in _UNCOUNTED_PATHS and await self._rate_limited(ip, now):
            return _too_many()
        if path in _AUTH_PATHS and _note_hit(self.auth_hits[ip], now, _MINUTE) > ss.auth_rate_limit_per_minute:
            return _too_many()
        if path == "/auth/register" and request.method == "POST":
            reg_hits = self.register_hits[ip]
            if _note_hit(reg_hits, now, _HOUR) > ss.register_per_hour_per_ip:
                return _too_many(retry_after=int(reg_hits[0] + _HOUR - now) + 1)
        if path == _USERNAME_CHECK_PATH:
            return self._username_check_refusal(ip, now)
        return None

    def _username_check_refusal(self, ip: str, now: float) -> Response | None:
        """The signup's live checks have their own budget, so typing a name
        never uses up the attempts the register button needs (_AUTH_PATHS)."""
        limit = site_settings.snapshot().username_check_per_minute
        checks = self.username_check_hits[ip]
        count = _note_hit(checks, now, _MINUTE)
        if count <= limit:
            return None
        if count == limit + 1:  # once per burst, not once per refused check
            _log.warning("username checks from %s over %d a minute", ip, limit)
        return _too_many(retry_after=int(checks[0] + _MINUTE - now) + 1)

    async def _note_probe(self, ip: str, path: str, now: float) -> None:
        ss = site_settings.snapshot()
        probes = _note_hit(self.probe_hits[ip], now, ss.probe_window_minutes * _MINUTE)
        if probes >= ss.probe_ban_threshold:
            await self._ban(ip, f"probing: {probes} unknown paths in {ss.probe_window_minutes} min (last: {path})")

    async def dispatch(self, request: Request, call_next) -> Response:
        # Every database read the guard needs happens in a thread: this runs
        # on the event loop, and a slow or exhausted pool must not stop it.
        if not site_settings.is_fresh():
            await anyio.to_thread.run_sync(site_settings.current)
        ip = client_ip(request)
        now = time.time()
        if ip in site_settings.snapshot().exempt_ips:
            return await call_next(request)

        await self._load_bans()
        rejection = self._banned_response(ip, now)
        if rejection is None:
            rejection = await self._bait_response(request, ip)
        if rejection is None:
            rejection = await self._throttle_response(request, ip, now)
        if rejection is not None:
            return rejection

        # Before the endpoint, not after it: the request holds a pooled
        # connection by then, and the cleanup needs one of its own.
        await self._housekeeping(now)
        response = await call_next(request)

        # Scanners map an API by walking paths that don't exist here at all.
        # Only routeless paths count, so a real client 404 (deleted media,
        # stale link) or 405 on an existing endpoint can never trip this.
        # A valid signed token also exempts: an outdated app calling an
        # endpoint that no longer exists must not get its users banned.
        if response.status_code == 404 and _matches_no_route(request) and not _has_valid_token(request):
            await self._note_probe(ip, request.url.path, now)
        return response


class SecurityHeadersMiddleware(BaseHTTPMiddleware):
    """Baseline hardening headers.

    The admin panel (settings.admin_path) is server-rendered HTML with
    inline <style>/<script> blocks, so it gets a CSP that permits those; the
    Turnstile widget page (users/turnstile.py's widget_html) is also
    server-rendered HTML — it needs its own inline <style>/<script> plus
    Cloudflare's own https://challenges.cloudflare.com script and iframe —
    so it gets a third, narrowly-scoped CSP, and it alone may be framed: the
    app shows it inside its own sign-up screen, whose origin differs per
    platform, and the page has no session or action worth clickjacking. The
    account-deletion page
    (routers/auth.py) is server-rendered HTML too and gets a fourth. Every
    other route is JSON-only and gets the strict `default-src 'none'`.

    The admin panel also gets `Referrer-Policy: same-origin` instead of
    `no-referrer`: per the Fetch spec, the Origin header on non-GET
    non-CORS requests follows the page's referrer policy, so under
    `no-referrer` browsers send `Origin: null` on the panel's own form
    POSTs — which OriginCheckMiddleware (rightly) rejects. `same-origin`
    still keeps the referrer from leaking off-site. The account-deletion page
    posts a form back to itself, so it gets `same-origin` for the same reason.

    The admin panel's replies also carry `Cache-Control: no-transform`, which
    stops Cloudflare rewriting them: its Email Address Obfuscation turns every
    address into "[email protected]" plus a script that decodes them on page
    load only, so a table the Refresh button swaps in kept the placeholder.
    """

    async def dispatch(self, request: Request, call_next):
        response = await call_next(request)
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["X-Frame-Options"] = "DENY"
        if is_admin_path(request.url.path):
            response.headers["Referrer-Policy"] = "same-origin"
            _forbid_proxy_rewrites(response)
            response.headers["Content-Security-Policy"] = (
                "default-src 'self'; style-src 'self' 'unsafe-inline'; "
                "script-src 'self' 'unsafe-inline'; frame-ancestors 'none'"
            )
        elif request.url.path.startswith("/auth/turnstile-widget/"):
            response.headers["Referrer-Policy"] = "no-referrer"
            del response.headers["X-Frame-Options"]
            response.headers["Content-Security-Policy"] = (
                "default-src 'none'; style-src 'unsafe-inline'; "
                "script-src 'unsafe-inline' https://challenges.cloudflare.com; "
                "frame-src https://challenges.cloudflare.com; "
                "connect-src 'self' https://challenges.cloudflare.com; "
                "frame-ancestors *"
            )
        elif request.url.path == "/auth/account-deletion":
            # The web deletion page Google Play links to: its own inline
            # <style> and a form that posts back to itself, nothing else.
            # same-origin, not no-referrer: its form POST must carry the page's
            # Origin, or OriginCheckMiddleware refuses it (see the docstring).
            response.headers["Referrer-Policy"] = "same-origin"
            response.headers["Content-Security-Policy"] = (
                "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'"
            )
        else:
            response.headers["Referrer-Policy"] = "no-referrer"
            # The root is the one API reply people open in a browser tab.
            # Firefox applies the page's CSP to its tab icon, so the root
            # alone may load same-origin images (the favicon); every other
            # reply stays at "nothing".
            images = " img-src 'self';" if request.url.path == "/" else ""
            response.headers["Content-Security-Policy"] = f"default-src 'none';{images} frame-ancestors 'none'"
        response.headers["Strict-Transport-Security"] = "max-age=31536000; includeSubDomains"
        return response


def _forbid_proxy_rewrites(response: Response) -> None:
    """Add `no-transform` to the reply's Cache-Control, keeping what it had."""
    current = response.headers.get("Cache-Control", "")
    if "no-transform" not in current:
        response.headers["Cache-Control"] = f"{current}, no-transform" if current else "no-transform"


_UNSAFE_METHODS = {"POST", "PUT", "PATCH", "DELETE"}


class OriginCheckMiddleware(BaseHTTPMiddleware):
    """Rejects cross-site browser requests that carry a mismatched Origin.

    App auth is a bearer token, not a cookie, so classic CSRF (a forged
    request riding the victim's session cookie) doesn't apply there; this is
    defense-in-depth for a browser client that sends the token anyway.
    Non-browser clients (the app, curl, server-to-server) don't send an
    Origin header at all, so they're unaffected.

    The admin panel is different: its session is a cookie (see
    users/admin_session.py), so its POSTs are CSRF-exposed. The cookie is
    SameSite=Strict, but SameSite treats every *.renar.app host as the same
    site, so a page on the web app's origin could still ride it. Admin paths
    therefore accept only the panel's own origin, never the CORS allowlist.

    Browsers send Origin on POST/PUT/PATCH/DELETE even for same-origin
    requests (e.g. the admin panel's own <form method="post"> actions), so
    the request's own origin must be accepted alongside the CORS allowlist.
    """

    async def dispatch(self, request: Request, call_next):
        if request.method in _UNSAFE_METHODS:
            origin = request.headers.get("origin")
            if origin:
                self_origin = f"{request_scheme(request)}://{request.headers.get('host', '')}"
                cors_applies = not is_admin_path(request.url.path)
                allowed = origin == self_origin or (cors_applies and origin in settings.cors_origins)
                if not allowed:
                    _log.warning(
                        "blocked %s %s: Origin %r matches neither self (%s) nor CORS_ORIGINS %s",
                        request.method,
                        request.url.path,
                        origin,
                        self_origin,
                        settings.cors_origins,
                    )
                    return JSONResponse(
                        status_code=403,
                        content={"detail": "Origin not allowed"},
                    )
        return await call_next(request)
