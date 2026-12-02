#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.282446
Revised: 2026/12/01 10:28:23.980664
"""

import asyncio
import logging
import tomllib
from contextlib import asynccontextmanager, suppress
from importlib.metadata import PackageNotFoundError
from importlib.metadata import version as _pkg_version
from pathlib import Path

import anyio
from fastapi import FastAPI, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import HTMLResponse, JSONResponse, RedirectResponse, Response
from sqlalchemy.exc import DataError, DBAPIError

from . import site_settings, update_check
from ._devserver import exit_when_orphaned
from .config import settings
from .database import SessionLocal, engine
from .routers import (
    admin,
    app_releases,
    auth,
    blocks,
    comments,
    diary,
    events,
    export,
    images,
    imports,
    lists,
    media,
    notifications,
    premium,
    reviews,
    seasons,
    social,
    stats,
    streaming,
    svc,
    tmdb,
    upcoming,
)
from .routers.admin import login as admin_login
from .routers.admin._roles import AdminForbidden
from .schemas import HealthOut, RootOut
from .secret_key import MIN_SECRET_KEY_CHARS, PLACEHOLDER_SECRET_KEY_PREFIXES
from .social import notifier
from .users import admin_accounts, archive_reader
from .users.auth import AdminLoginRequired
from .users.cf_access import CloudflareAccessMiddleware
from .users.request_limits import BodyLimitMiddleware
from .users.security import AbuseGuardMiddleware, OriginCheckMiddleware, SecurityHeadersMiddleware
from .users.usage import UsageTrackingMiddleware

# Schema is managed by Alembic — run `alembic upgrade head` before starting.

logging.basicConfig(
    level=settings.log_level,
    format="%(asctime)s [%(levelname)-8s] %(name)s: %(message)s",
    datefmt="%Y-%m-%d %H:%M:%S",
)
# httpx and its transport log request URLs, and TMDB's carries the API key;
# py7zr and Pillow log their parsing step by step at DEBUG.
for _noisy in ("httpx", "httpcore", "py7zr", "PIL"):
    logging.getLogger(_noisy).setLevel(logging.WARNING)
_log = logging.getLogger(__name__)

# Read once at import: a missing icon is a packaging bug and should fail
# loudly here (FileNotFoundError names the path), not as a broken tab icon.
_FAVICON_BYTES = (Path(__file__).parent / "static" / "favicon.ico").read_bytes()
# The publisher's original logo, unchanged from the Breren site, for the
# admin panel's About card (an <img>, so its own light/dark colours apply).
_BREREN_LOGO_BYTES = (Path(__file__).parent / "static" / "breren-logo.svg").read_bytes()


def backend_version() -> str:
    """Installed package version; falls back to pyproject.toml for source checkouts."""
    try:
        return _pkg_version("renar-backend")
    except PackageNotFoundError:
        pass
    pyproject = Path(__file__).resolve().parents[2] / "pyproject.toml"
    try:
        with pyproject.open("rb") as f:
            return tomllib.load(f)["project"]["version"]
    except (OSError, KeyError):
        _log.warning("backend version unknown: no dist metadata or pyproject.toml")
        return "unknown"


# What .env.example ships and what config.py falls back to: anyone can read
# them, so a server signing with either hands out forgeable app tokens and
# admin cookies. 32 characters is the floor for a key typed by hand.
def refuse_a_forgeable_secret_key(secret_key: str) -> None:
    """Stop the start-up (the server listens on every interface) when
    SECRET_KEY is a published placeholder or too short to be secret."""
    if secret_key.startswith(PLACEHOLDER_SECRET_KEY_PREFIXES) or len(secret_key) < MIN_SECRET_KEY_CHARS:
        _log.critical("SECRET_KEY is a placeholder or under %d characters; not starting", MIN_SECRET_KEY_CHARS)
        raise RuntimeError(
            f"Set SECRET_KEY in .env to a random string of at least {MIN_SECRET_KEY_CHARS} characters "
            '(python -c "import secrets; print(secrets.token_urlsafe(48))")'
        )


def refuse_a_leftover_admin_login() -> None:
    """Stop the start-up while .env still holds the retired shared admin login."""
    with SessionLocal() as db:
        problem = admin_accounts.leftover_login_problem(db)
    if problem:
        _log.critical("not starting: %s", problem)
        raise RuntimeError(problem)


@asynccontextmanager
async def lifespan(app: FastAPI):
    # As a reload worker, die with the reloader instead of becoming a
    # zombie that squats the port with stale code (see _devserver).
    exit_when_orphaned()
    # Lets a running self-update tell this fresh worker from the old one.
    update_check.write_worker_marker()
    # Every plain `def` route (most of the API) runs on this shared pool.
    # anyio's default of 40 was measured saturating during an ordinary grid
    # load: opening a poster-heavy view alone can fire 90+ concurrent
    # /tmdb/image requests, each holding a thread for its outbound TMDB/CDN
    # round trip — enough on its own to queue out other endpoints (e.g.
    # /upcoming) behind it for the length of that burst. The image proxy now
    # has its own isolated limiter (see routers/tmdb.py's _image_limiter), so
    # this pool mainly serves everything else; still raised from the default
    # for headroom under concurrent users.
    anyio.to_thread.current_default_thread_limiter().total_tokens = 80
    refuse_a_forgeable_secret_key(settings.secret_key)
    await asyncio.to_thread(refuse_a_leftover_admin_login)
    archive_reader.allow()
    # The settings every event-loop reader takes its snapshot from (client_ip
    # too, guard or no guard): loaded before the first request, then kept fresh.
    await asyncio.to_thread(site_settings.current)
    checkers = [asyncio.create_task(site_settings.keep_fresh()), *notifier.start_periodic_tasks()]
    yield
    archive_reader.stop()  # nothing else would: an upload being read would hold the shutdown up
    for checker in checkers:
        checker.cancel()
    for checker in checkers:
        with suppress(asyncio.CancelledError):
            await checker


# openapi_url=None also kills /docs and /redoc — scanners use the schema to
# map every endpoint, so it stays off unless ENABLE_DOCS=true in .env.
app = FastAPI(
    title="Renar API",
    version=backend_version(),
    lifespan=lifespan,
    openapi_url="/openapi.json" if settings.enable_docs else None,
)


def install_middleware(target: FastAPI, abuse_guard: type[AbuseGuardMiddleware] | None) -> None:
    """Add the middleware stack, innermost first. `abuse_guard` is the guard
    class to install, or None to leave it out.

    UsageTrackingMiddleware is added (and therefore wrapped) before
    AbuseGuard, so AbuseGuard sits outside it: a banned/flooded request is
    rejected before ever reaching UsageTracking, instead of reaching it and
    being filtered out there via scope["route"] (still unset for
    short-circuited requests, so a route that slips past AbuseGuard some
    other way is still never mis-recorded).

    CloudflareAccessMiddleware is added before AbuseGuard too, so bans
    apply first; its 404 never counts as a probe, because AbuseGuard
    only counts paths that match no route.

    BodyLimitMiddleware is innermost: a banned or throttled caller is turned
    away before it, and its refusal inside a body read reaches the route's
    own exception handling."""
    target.add_middleware(BodyLimitMiddleware)
    target.add_middleware(UsageTrackingMiddleware)
    target.add_middleware(CloudflareAccessMiddleware)
    if abuse_guard is not None:
        target.add_middleware(abuse_guard)
    target.add_middleware(SecurityHeadersMiddleware)
    target.add_middleware(OriginCheckMiddleware)
    target.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origins,
        allow_credentials=True,
        allow_methods=["GET", "POST", "PUT", "PATCH", "DELETE"],
        allow_headers=["Authorization", "Content-Type", "X-UTC-Offset"],
        # GET /media's page size after the plan cap (routers/media.py)
        expose_headers=["X-Page-Size"],
    )


install_middleware(app, abuse_guard=AbuseGuardMiddleware if settings.abuse_guard_enabled else None)

app.include_router(auth.router)
# reviews.router uses literal /media/reviews paths and must be registered
# before media.router's /media/{item_id} — Starlette matches route order, so
# the wildcard path param would otherwise swallow "reviews" as an item_id.
app.include_router(reviews.router)
app.include_router(media.router)
app.include_router(seasons.router)
app.include_router(tmdb.router)
app.include_router(stats.router)
app.include_router(streaming.router)
# before social: GET /users/blocked must win over GET /users/{user_id}
app.include_router(blocks.router)
app.include_router(social.router)
app.include_router(comments.router)
app.include_router(lists.router)
app.include_router(notifications.router)
app.include_router(events.router)
app.include_router(images.router)
app.include_router(upcoming.router)
app.include_router(diary.router)
app.include_router(imports.router)
app.include_router(export.router)
app.include_router(premium.router)
app.include_router(app_releases.router)
app.include_router(admin.router)
app.include_router(svc.router)


@app.get("/", response_model=RootOut)
def home():
    # Lets a browser (e.g. a phone checking the server address) confirm
    # the API is reachable instead of getting a bare 404.
    return {"status": "ok", "message": "Connection to Renar OK", "version": app.version}


@app.get("/breren-logo.svg", include_in_schema=False)
def breren_logo():
    return Response(_BREREN_LOGO_BYTES, media_type="image/svg+xml", headers={"Cache-Control": "public, max-age=86400"})


@app.get("/favicon.ico", include_in_schema=False)
def favicon():
    """The renar tile for the browser tab, on the API root and every admin
    page. Cached for a day: it almost never changes, and without the header
    browsers re-fetch it often."""
    return Response(_FAVICON_BYTES, media_type="image/x-icon", headers={"Cache-Control": "public, max-age=86400"})


@app.get("/health", response_model=HealthOut)
def health():
    return {"status": "ok"}


# psycopg3 auto-prepares statements reused ~5+ times per connection. DDL that
# alters/recreates a table (an Alembic migration, run out-of-process via
# `alembic upgrade head`) invalidates plans already cached on this app's own
# pooled connections from before the migration ran — the next query on one of
# those connections raises "cached plan must not change result type" (see
# docs/design-decisions.md). Rather than requiring a manual app restart after every
# migration, disposing the pool here self-heals it: only this one in-flight
# request (which was going to fail either way) gets a 503, and every request
# after it gets a fresh connection with no stale plan.
_STALE_PLAN_MARKER = "cached plan must not change result type"


@app.exception_handler(AdminLoginRequired)
async def _handle_admin_login_required(request: Request, exc: AdminLoginRequired) -> Response:
    """No admin session: a page view goes to the login page (then back), but
    a form POST gets a 401 page instead; redirecting would silently drop the
    submitted form and make the action look done."""
    if exc.method in ("GET", "HEAD"):
        return RedirectResponse(admin_login.login_url(exc.path_with_query), status_code=303)
    return HTMLResponse(admin_login.session_expired_page(), status_code=401)


@app.exception_handler(AdminForbidden)
async def _handle_admin_forbidden(request: Request, exc: AdminForbidden) -> Response:
    return HTMLResponse(admin_login.admins_only_page(exc.needs_password), status_code=403)


@app.exception_handler(DBAPIError)
async def _handle_stale_prepared_plan(request: Request, exc: DBAPIError) -> JSONResponse:
    if _STALE_PLAN_MARKER not in str(exc.orig):
        raise exc
    _log.warning("stale prepared plan detected (likely post-migration) — disposing connection pool")
    engine.dispose()
    return JSONResponse(status_code=503, content={"detail": "Temporary server error, please retry"})


@app.exception_handler(DataError)
async def _handle_unstorable_value(request: Request, exc: DataError) -> JSONResponse:
    """Translate "this value doesn't fit the column it targets" into a 422.

    psycopg raises `DataError` (SQLAlchemy wraps it as `sqlalchemy.exc.DataError`)
    for a whole family of caller-supplied values Postgres refuses outright:
    an integer beyond `INTEGER`'s ±2**31 range (`NumericValueOutOfRange`), a
    string longer than a `String(n)` column (`StringDataRightTruncation`), a
    NUL byte anywhere in a text value. Every one of those is the *client's*
    data being wrong for the field, i.e. exactly what 422 means — but with no
    handler they escaped as unhandled 500s.

    Why one handler instead of per-field validators: the 2026-09-03 fuzz pass
    fixed this shape field-by-field (`SafeStr`, `PG_INT32_MAX`) for request
    *bodies*, where a Pydantic model gives you one obvious place to put the
    bound. The same crash reaches the DB through path params, query params
    and `Form(...)` fields too — `GET /media/{item_id}` with `item_id=2**40`,
    `GET /admin/comments?user_id=2**40`, every `int = Form(...)` on
    `POST /admin/settings` — across ~60 parameters on a dozen routers, with
    every future route free to reintroduce it. Postgres is the authority on
    what fits its own columns, so the check belongs at the one layer that
    always sees the answer. Per-field bounds stay where they already are:
    they give better messages, and they stop the round trip earlier.

    Not a silent swallow: the original driver error is logged at WARNING with
    the method and path, so a `DataError` caused by a *server-side* value
    (rather than a caller's) is still visible in the logs rather than being
    quietly relabelled a client error.
    """
    _log.warning("value rejected by the database as unstorable: %s %s: %s", request.method, request.url.path, exc.orig)
    return JSONResponse(
        status_code=422,
        content={"detail": "A value in the request is out of range or otherwise unstorable for its field"},
    )


class _ShutdownCancellationSilencer:
    """Swallows the CancelledError that tears through an open connection
    (e.g. the SSE stream in routers/events.py) when the process is Ctrl+C'd.

    asyncio.CancelledError (and anyio.WouldBlock, raised as its proximate
    cause here) are BaseException subclasses, so they skip every
    `except Exception` in the FastAPI/Starlette stack — including
    ServerErrorMiddleware — and land straight in uvicorn's run_asgi, which
    logs them as "Exception in ASGI application" with a multi-frame
    traceback. The interrupt itself is expected and harmless; only the
    traceback is noise, so it's downgraded to one clean log line here,
    at the one layer outside the FastAPI middleware stack uvicorn calls
    directly.
    """

    def __init__(self, app):
        self.app = app

    async def __call__(self, scope, receive, send):
        try:
            await self.app(scope, receive, send)
        except (asyncio.CancelledError, anyio.WouldBlock):
            if scope["type"] != "http":
                raise
            _log.info("connection torn down by shutdown: %s %s", scope.get("method"), scope.get("path"))


# What uvicorn actually serves. Kept separate from `app` so tests
# (TestClient(app), dependency_overrides, ...) keep using the plain
# FastAPI instance untouched.
asgi_app = _ShutdownCancellationSilencer(app)
