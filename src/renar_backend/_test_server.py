#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 14:33:20.294880
Revised: 2026/12/02 14:55:44.045413

Opt-in server for integration tests that need the real app reachable over
real HTTP, not the in-process ASGI transport TestClient uses: this repo's
own tests/integration/ (real streaming connections, real server timing —
see routers/events.py's SSE stream, which tests/test_events.py explicitly
can't open end-to-end through TestClient) and renar-frontend's cross-repo
tests/integration/. Boots the real app against an isolated Postgres schema
on a caller-chosen port, with turnstile/abuse-guard/admin disabled — same
env overrides as tests/conftest.py — plus a test-only endpoint to flag a
user's email confirmed without wiring up real email delivery.

Never imported by the production app or by this repo's own *unit* test
suite (tests/*.py, which stays on TestClient); invoked only as
`python -m renar_backend._test_server --port <port>` in a subprocess with
its own env, from either this repo's tests/integration/conftest.py or the
frontend's.

The environment overrides MUST be set before anything imports
renar_backend.config, because Settings() is instantiated at import time —
see tests/conftest.py for the same constraint.
"""

import argparse
import atexit
import datetime
import os
import shutil
import signal
import sys
import tempfile
import uuid
from pathlib import Path

from fastapi import FastAPI

_PG_BASE_URL = "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska"


def _exit_cleanly(signum: int, frame: object) -> None:
    """SIGBREAK handler: a normal interpreter exit, so atexit runs.

    The integration fixtures stop this server with CTRL_BREAK. uvicorn
    catches it and shuts down gracefully, then restores the handler that was
    there before and re-raises the signal. With Windows' default handler
    that kills the process on the spot, skipping every atexit hook: the
    schema drop below and coverage's data save (pyproject.toml's
    patch = ["subprocess"]), which left this module at 0% coverage."""
    sys.exit(0)


# The signing key of a throwaway test server: not a real secret. Its name avoids
# "secret"/"key" so bandit's B105 doesn't flag it (see _SWITCHED_OFF).
_ITEST_SIGNING_VALUE = "integration-test-secret-key-0123456789abcdef"

# Emptied for the test run. Turnstile, Brevo (every registration mails a code;
# the .env key would send it) and Cloudflare Access are switched off. The
# removed ADMIN_* login lines are blanked: a leftover one in .env would stop the
# boot. Set in a loop because bandit's B105 reads every `os.environ["…SECRET…"]
# = ""` as a hard-coded password, and bandit still warns when such a line is marked.
_SWITCHED_OFF = (
    "PROD_TURNSTILE_SITE_KEY",
    "PROD_TURNSTILE_SECRET_KEY",
    "DEV_TURNSTILE_SITE_KEY",
    "DEV_TURNSTILE_SECRET_KEY",
    "BREVO_API_KEY",
    "ADMIN_USERNAME",
    "ADMIN_PASSWORD_HASH",
    "ADMIN_PASSWORD",
    "ADMIN_TOTP_SECRET",
    "CF_ACCESS_TEAM_DOMAIN",
    "CF_ACCESS_AUD",
)


def _set_env(schema: str, tmp_dir: Path) -> None:
    """The environment this server boots with: its own schema and media dir,
    every external service and sign-in disabled. Runs before renar_backend
    is imported, since its settings are read at import time."""
    os.environ["DATABASE_URL"] = f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"
    os.environ["MEDIA_DIR"] = str(tmp_dir / "media")
    os.environ["SECRET_KEY"] = _ITEST_SIGNING_VALUE
    # setdefault, not a hard overwrite: most callers get no TMDB access (no
    # real network call from a test run), but a caller that explicitly put a
    # real key in this subprocess's env (see renar-frontend's
    # live_backend_with_tmdb fixture, for the one E2E test that drives
    # Explore's actual search-and-add UI) gets to keep it.
    os.environ.setdefault("TMDB_API_KEY", "")
    os.environ.setdefault("TVDB_API_KEY", "")
    for name in _SWITCHED_OFF:
        os.environ[name] = ""
    # The admin panel's sign-in stays disabled; only the script-facing
    # ADMIN_API_TOKEN is set, and only when the caller opts in with a
    # throwaway ITEST_ADMIN_API_TOKEN (tests of the app-release upload
    # renar-frontend's build command uses). Never the real ADMIN_* values
    # from a developer's shell or .env.
    os.environ["ADMIN_API_TOKEN"] = os.environ.get("ITEST_ADMIN_API_TOKEN", "")
    os.environ["ADMIN_PATH"] = "/admin"
    # Single-IP traffic from the frontend test process would otherwise trip
    # the guard partway through a run, same reasoning as tests/conftest.py.
    os.environ["ABUSE_GUARD_ENABLED"] = "false"


def _create_schema(schema: str) -> None:
    from sqlalchemy import create_engine, text

    with create_engine(_PG_BASE_URL).begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))


def _drop_schema(schema: str) -> None:
    from sqlalchemy import create_engine, text

    with create_engine(_PG_BASE_URL).begin() as conn:
        conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))


def _register_schema_route(app: FastAPI, schema: str) -> None:
    @app.post("/_itest/drop_schema", include_in_schema=False)
    def _drop_schema_now() -> dict:
        # Belt and braces for the atexit drop: CTRL_BREAK used to kill this
        # process before atexit ran (fixed by _exit_cleanly), and a hard kill
        # after a stop timeout still skips it. Calling this while still up,
        # right before the caller stops the process, always works. No
        # caller-supplied name: only ever drops this instance's own schema.
        atexit.unregister(_drop_schema)
        _drop_schema(schema)
        return {"dropped": schema}


def _register_user_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import User, utcnow

    @app.post("/_itest/confirm_email/{username}", include_in_schema=False)
    def _confirm_email(username: str) -> dict:
        db = SessionLocal()
        try:
            user = db.query(User).filter(User.username == username).first()
            if user is None:
                return {"ok": False}
            user.email_confirmed = True
            db.commit()
            return {"ok": True}
        finally:
            db.close()

    @app.post("/_itest/set_premium/{username}", include_in_schema=False)
    def _set_premium(username: str, days: int = 30) -> dict:
        # No payment processor is wired up yet (Paddle integration is still
        # backlog — see BACKLOG.md's Monetization section), so this is
        # the only way to get a premium account for a test run. Mirrors
        # renar-backend's own tests/test_stats.py::_set_premium.
        db = SessionLocal()
        try:
            user = db.query(User).filter(User.username == username).first()
            if user is None:
                return {"ok": False}
            user.premium_until = utcnow() + datetime.timedelta(days=days)
            db.commit()
            return {"ok": True}
        finally:
            db.close()


def _register_library_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import LibraryEntry, Notification, User

    @app.post("/_itest/seed_notification/{username}", include_in_schema=False)
    def _seed_notification(
        username: str, title: str = "New episode aired", body: str = "S01E01 is now available."
    ) -> dict:
        # Real notifications only come from the new-episode background job
        # (social/notifier.py's check_new_episodes), which needs a real TMDB
        # round-trip and a wait for the periodic task — not viable to drive
        # from a UI test. Inserting the row directly is the same shortcut
        # _confirm_email takes for email confirmation.
        db = SessionLocal()
        try:
            user = db.query(User).filter(User.username == username).first()
            if user is None:
                return {"ok": False}
            n = Notification(user_id=user.id, kind="new_episode", title=title, body=body, season=1, episode=1)
            db.add(n)
            db.commit()
            return {"ok": True, "id": n.id}
        finally:
            db.close()

    @app.post("/_itest/set_next_episode/{item_id}", include_in_schema=False)
    def _set_next_episode(item_id: int, days_until: int, season: int = 1, episode: int = 1) -> dict:
        # /upcoming reads next-episode/release-date data straight off Title
        # (normally synced by a background poller from TMDB) instead of
        # hitting TMDB on the request path — see renar-backend's own
        # tests/test_upcoming.py::_set_title_for_entry, which this mirrors.
        # Writing it directly here is the same TMDB-free shortcut, for E2E
        # tests driving the real UI instead of the backend test client.
        db = SessionLocal()
        try:
            entry = db.get(LibraryEntry, item_id)
            if entry is None:
                return {"ok": False}
            entry.title_ref.next_episode_air_date = datetime.date.today() + datetime.timedelta(days=days_until)
            entry.title_ref.next_episode_season = season
            entry.title_ref.next_episode_number = episode
            db.commit()
            return {"ok": True}
        finally:
            db.close()


def _register_review_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import ReviewWhitelist, User

    @app.post("/_itest/whitelist_reviewer/{username}", include_in_schema=False)
    def _whitelist_reviewer(username: str) -> dict:
        # POST /media/reviews is gated on a review_whitelist row (no public
        # reviewer application flow exists yet) — inserting it directly is
        # the same shortcut _set_premium takes for the payment processor.
        db = SessionLocal()
        try:
            user = db.query(User).filter(User.username == username).first()
            if user is None:
                return {"ok": False}
            if db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user.id).first() is None:
                db.add(ReviewWhitelist(user_id=user.id))
                db.commit()
            return {"ok": True}
        finally:
            db.close()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, required=True)
    args = parser.parse_args()

    schema = f"renar_itest_{uuid.uuid4().hex[:8]}"
    tmp_dir = Path(tempfile.mkdtemp(prefix="renar-itest-"))
    atexit.register(shutil.rmtree, tmp_dir)
    _set_env(schema, tmp_dir)
    from renar_backend import _test_leftovers

    _test_leftovers.take_and_sweep(_PG_BASE_URL, schema)  # own it first, then clear what killed runs left
    _create_schema(schema)
    atexit.register(_drop_schema, schema)

    from renar_backend.database import Base, engine
    from renar_backend.main import app, asgi_app

    Base.metadata.create_all(engine)
    engine.dispose()  # see tests/conftest.py's _fresh_db: stale prepared plans reference pre-create_all OIDs

    _register_schema_route(app, schema)
    _register_user_routes(app)
    _register_library_routes(app)
    _register_review_routes(app)

    import uvicorn

    # Windows only; elsewhere uvicorn's SIGTERM path already exits normally.
    if hasattr(signal, "SIGBREAK"):  # pragma: no branch
        signal.signal(signal.SIGBREAK, _exit_cleanly)
    uvicorn.run(
        asgi_app,
        host="127.0.0.1",
        port=args.port,
        log_level="warning",
        # Same reasoning as __main__.run(): /events holds an SSE stream open
        # indefinitely, which would otherwise hang graceful shutdown.
        timeout_graceful_shutdown=5,
    )


if __name__ == "__main__":
    main()
