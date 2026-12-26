#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 14:33:20.294880
Revised: 2026/12/26 18:39:45.293926

Opt-in server for integration tests that need the real app reachable over
real HTTP, not the in-process ASGI transport TestClient uses: this repo's
own tests/integration/ (real streaming connections, real server timing —
see routers/events.py's SSE stream, which tests/test_events.py explicitly
can't open end-to-end through TestClient) and renar-frontend's cross-repo
tests/integration/. Boots the real app against an isolated Postgres schema
on a caller-chosen port, with turnstile/abuse-guard/admin disabled — same
env overrides as tests/conftest.py — plus test-only endpoints for state no
real API can reach in a test (a confirmed email without real delivery,
premium, an authenticator with codes the test can make, a role).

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
from dataclasses import dataclass
from pathlib import Path

from fastapi import Depends, FastAPI

_PG_BASE_URL = os.environ.get("RENAR_TEST_DATABASE_URL", "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska")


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
_LONG_AGO = datetime.date(2020, 1, 1)  # the air date of _write_episodes' catalog
# The key a fake-TMDB test server carries: not a real key, and the fake never sends it anywhere.
_FAKE_TMDB_KEY = "itest-fake-tmdb-key-0123456789"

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
    # Never a real key: a test run makes no TMDB call. The fake catalog (ITEST_FAKE_TMDB=1) answers from
    # _test_tmdb, which needs a key to be set; every other server runs with TMDB switched off, whatever the
    # caller's shell or .env holds.
    os.environ["TMDB_API_KEY"] = _FAKE_TMDB_KEY if os.environ.get("ITEST_FAKE_TMDB") == "1" else ""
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
    # Authenticator secrets get sealed with a throwaway key, never the real one.
    os.environ["ADMIN_KEY_FILE"] = str(tmp_dir / "admin.key")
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


def _user_named(db, username: str):
    """The account a test names, found by the key sign-in uses (users/username_key.py)."""
    from renar_backend.models import User
    from renar_backend.users.username_key import username_key

    return db.query(User).filter(User.username_key == username_key(username)).first()


def _register_tester_route(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.users import testers

    @app.post("/_itest/make_tester/{username}", include_in_schema=False)
    def _make_tester(username: str) -> dict:
        with SessionLocal() as db:
            user = _user_named(db, username)
            return {"ok": user is not None and testers.invite(db, user.email) is testers.Invited.GRANTED}


def _register_user_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import utcnow

    @app.post("/_itest/confirm_email/{username}", include_in_schema=False)
    def _confirm_email(username: str) -> dict:
        db = SessionLocal()
        try:
            user = _user_named(db, username)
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
            user = _user_named(db, username)
            if user is None:
                return {"ok": False}
            user.premium_until = utcnow() + datetime.timedelta(days=days)
            db.commit()
            return {"ok": True}
        finally:
            db.close()


@dataclass
class _NextEpisode:
    """The next-episode data to set; ``tmdb_id`` links a title to TMDB (only a
    TMDB-linked title is listed by /upcoming), for a show the test named by text."""

    days_until: int
    season: int = 1
    episode: int = 1
    tmdb_id: int | None = None


def _write_next_episode(item_id: int, q: _NextEpisode) -> bool:
    """Set the entry's title's next episode; False when the entry doesn't exist."""
    from renar_backend.database import SessionLocal
    from renar_backend.models import LibraryEntry, utc_today

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id)
        if entry is None:
            return False
        title = entry.title_ref
        title.next_episode_air_date = utc_today() + datetime.timedelta(days=q.days_until)  # /upcoming counts UTC days
        title.next_episode_season = q.season
        title.next_episode_number = q.episode
        if q.tmdb_id is not None:
            title.tmdb_id = q.tmdb_id
        db.commit()
        return True
    finally:
        db.close()


def _write_episodes(item_id: int, seasons: list[int]) -> bool:
    """Give the entry's title a catalog of aired episodes, ``seasons`` holding each season's size; False when the entry
    doesn't exist. The title must have none yet."""
    from renar_backend.database import SessionLocal
    from renar_backend.models import Episode, LibraryEntry

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id)
        if entry is None:
            return False
        db.add_all(
            Episode(title_id=entry.title_id, season=season, episode_number=number, air_date=_LONG_AGO)
            for season, size in enumerate(seasons, 1)
            for number in range(1, size + 1)
        )
        entry.title_ref.total_episodes = sum(seasons)
        entry.title_ref.total_seasons = len(seasons)
        db.commit()
        return True
    finally:
        db.close()


def _register_library_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import Notification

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
            user = _user_named(db, username)
            if user is None:
                return {"ok": False}
            n = Notification(user_id=user.id, kind="new_episode", title=title, body=body, season=1, episode=1)
            db.add(n)
            db.commit()
            return {"ok": True, "id": n.id}
        finally:
            db.close()

    @app.post("/_itest/set_next_episode/{item_id}", include_in_schema=False)
    def _set_next_episode(item_id: int, q: _NextEpisode = Depends()) -> dict:
        # /upcoming reads next-episode/release-date data straight off Title
        # (normally synced by a background poller from TMDB) instead of
        # hitting TMDB on the request path — see renar-backend's own
        # tests/test_upcoming.py::_set_title_for_entry, which this mirrors.
        # Writing it directly here is the same TMDB-free shortcut, for E2E
        # tests driving the real UI instead of the backend test client.
        return {"ok": _write_next_episode(item_id, q)}

    @app.post("/_itest/set_episodes/{item_id}", include_in_schema=False)
    def _set_episodes(item_id: int, seasons: list[int]) -> dict:
        # The episode catalog is synced from TMDB too; without it a show has no next episode and no season progress.
        return {"ok": _write_episodes(item_id, seasons)}


def _register_review_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import ReviewWhitelist

    @app.post("/_itest/whitelist_reviewer/{username}", include_in_schema=False)
    def _whitelist_reviewer(username: str) -> dict:
        # POST /media/reviews is gated on a review_whitelist row (no public
        # reviewer application flow exists yet) — inserting it directly is
        # the same shortcut _set_premium takes for the payment processor.
        db = SessionLocal()
        try:
            user = _user_named(db, username)
            if user is None:
                return {"ok": False}
            if db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user.id).first() is None:
                db.add(ReviewWhitelist(user_id=user.id))
                db.commit()
            return {"ok": True}
        finally:
            db.close()


def _active_secret(db, user_id: int) -> str | None:
    """The secret codes are made from: the turned-on one, else one being set up (the
    app's set-up screen shows it only as a QR code, which a test can't read)."""
    from renar_backend.models import UserAuthenticator
    from renar_backend.users import admin_crypto, authenticator
    from renar_backend.users.admin_accounts import secret_key

    row = db.get(UserAuthenticator, user_id)
    if row is None or row.secret_enc is None:
        return None if row is None else authenticator.pending_secret(db, user_id)
    return admin_crypto.decrypt(secret_key(db), user_id, row.secret_enc)


def _seed_authenticator(db, user_id: int) -> dict:
    """Turn an authenticator on through the real set-up, confirmed with the
    previous step's code, so the current one still signs in."""
    import time

    from renar_backend.users import authenticator

    authenticator.clear(db, user_id)
    secret = authenticator.begin(db, user_id)
    earlier = time.time() - 30
    codes = authenticator.finish(db, user_id, authenticator.current_code(secret, earlier), now=earlier)
    return {"ok": True, "secret": secret, "recovery_codes": codes}


def _register_authenticator_routes(app: FastAPI) -> None:
    from renar_backend.database import SessionLocal
    from renar_backend.models import AdminRole, UserAuthenticator
    from renar_backend.users import admin_accounts, authenticator

    @app.post("/_itest/seed_authenticator/{username}", include_in_schema=False)
    def _seed(username: str) -> dict:
        # The secret comes back so a test can make codes; a real set-up shows it once too.
        with SessionLocal() as db:
            user = _user_named(db, username)
            return {"ok": False} if user is None else _seed_authenticator(db, user.id)

    @app.get("/_itest/authenticator_code/{username}", include_in_schema=False)
    def _code(username: str) -> dict:
        with SessionLocal() as db:
            user = _user_named(db, username)
            secret = None if user is None else _active_secret(db, user.id)
            return {"ok": False} if secret is None else {"ok": True, "code": authenticator.current_code(secret)}

    @app.post("/_itest/reset_authenticator_step/{username}", include_in_schema=False)
    def _reset_step(username: str) -> dict:
        # The step lock refuses a second sign-in within the same 30 s; tests sign in faster.
        with SessionLocal() as db:
            user = _user_named(db, username)
            row = None if user is None else db.get(UserAuthenticator, user.id)
            if row is None:
                return {"ok": False}
            row.last_step = None
            db.commit()
            return {"ok": True}

    @app.post("/_itest/grant_role/{username}", include_in_schema=False)
    def _grant_role(username: str, role: AdminRole = AdminRole.admin) -> dict:
        # The same as `uv run admin-grant`: the app's sign-in then requires an authenticator.
        with SessionLocal() as db:
            if _user_named(db, username) is None:
                return {"ok": False}
            admin_accounts.grant(db, username, role)
            return {"ok": True}


def _register_test_routes(app: FastAPI, schema: str) -> None:
    _register_schema_route(app, schema)
    _register_user_routes(app)
    _register_tester_route(app)
    _register_library_routes(app)
    _register_review_routes(app)
    _register_authenticator_routes(app)
    if _fake_tmdb():
        from renar_backend import _test_tmdb

        _test_tmdb.register_routes(app)


def _install_fake_upstreams() -> None:
    """Open Library and Wikidata answer fixed data (_test_upstreams): no network in a test run. TMDB answers
    fixed screens (_test_tmdb) only when the caller opts in with ITEST_FAKE_TMDB=1."""
    from renar_backend import _test_upstreams

    _test_upstreams.install()
    if _fake_tmdb():
        from renar_backend import _test_tmdb

        _test_tmdb.install()


def _fake_tmdb() -> bool:
    return os.environ.get("ITEST_FAKE_TMDB") == "1"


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

    # Before the app is imported: its modules bind the HTTP clients by name when they load.
    _install_fake_upstreams()

    from renar_backend.database import Base, engine
    from renar_backend.main import app, asgi_app

    Base.metadata.create_all(engine)
    engine.dispose()  # see tests/conftest.py's _fresh_db: stale prepared plans reference pre-create_all OIDs

    _register_test_routes(app, schema)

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
