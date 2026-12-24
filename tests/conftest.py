#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:16.707791
Revised: 2026/12/24 17:43:23.183195

Shared fixtures: isolated Postgres schema, media dir, and API test client.

The environment overrides MUST be set before anything imports
renar_backend.config, because Settings() is instantiated at import time.

Tests run against the local Postgres server (see docs on the `reska`
scratch account), in a schema unique to this test run so concurrent runs
and dev data never collide; the schema is dropped at process exit.
"""

import atexit
import os
import shutil
import tempfile
import uuid
from contextlib import contextmanager
from pathlib import Path

_TMP = Path(tempfile.mkdtemp(prefix="renar-tests-"))
atexit.register(shutil.rmtree, _TMP)  # first registered, so last to run
# RENAR_TEST_DATABASE_URL points the suite at another Postgres (docs/environment-variables.md, Test-only).
_PG_BASE_URL = os.environ.get("RENAR_TEST_DATABASE_URL", "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska")
_SCHEMA = f"renar_test_{uuid.uuid4().hex[:8]}"
os.environ["DATABASE_URL"] = f"{_PG_BASE_URL}?options=-csearch_path%3D{_SCHEMA}"
os.environ["MEDIA_DIR"] = str(_TMP / "media")
os.environ["SECRET_KEY"] = "test-secret-key-0123456789abcdef"
os.environ["TMDB_API_KEY"] = ""
os.environ["TVDB_API_KEY"] = ""
# Real keys in .env (for live/manual testing) must never leak into the suite —
# test_turnstile.py configures them per-test via monkeypatch instead, and
# every other register() call in the suite expects the check to no-op.
os.environ["PROD_TURNSTILE_SITE_KEY"] = ""
os.environ["PROD_TURNSTILE_SECRET_KEY"] = ""
os.environ["DEV_TURNSTILE_SITE_KEY"] = ""
os.environ["DEV_TURNSTILE_SECRET_KEY"] = ""
# Every registration mails a code; with the .env key that is live mail.
os.environ["BREVO_API_KEY"] = ""
# A developer's .env may still carry the retired shared admin login, which
# stops the server at start-up (users/admin_accounts.py).
os.environ["ADMIN_USERNAME"] = ""
os.environ["ADMIN_PASSWORD_HASH"] = ""
os.environ["ADMIN_PASSWORD"] = ""
os.environ["ADMIN_TOTP_SECRET"] = ""
os.environ["ADMIN_API_TOKEN"] = ""
os.environ["ADMIN_PATH"] = "/admin"
# test_cf_access.py turns the Access check on per test.
os.environ["CF_ACCESS_TEAM_DOMAIN"] = ""
os.environ["CF_ACCESS_AUD"] = ""
# All test traffic comes from one fake IP; the guard would ban it.
# test_security.py builds its own app to exercise the middleware.
os.environ["ABUSE_GUARD_ENABLED"] = "false"

import bcrypt  # noqa: E402 after the test environment above is set
import httpx  # noqa: E402 after the test environment above is set
import pytest  # noqa: E402 after the test environment above is set
from fastapi.testclient import TestClient  # noqa: E402 after the test environment above is set
from hypothesis import HealthCheck  # noqa: E402 after the test environment above is set
from hypothesis import settings as hypothesis_settings  # noqa: E402 after the test environment above is set
from sqlalchemy import create_engine, text  # noqa: E402 after the test environment above is set

from renar_backend import _test_leftovers  # noqa: E402 after the test environment above is set
from renar_backend.config import settings  # noqa: E402 after the test environment above is set
from renar_backend.database import Base, SessionLocal, engine  # noqa: E402 after the test environment above is set
from renar_backend.main import app  # noqa: E402 after the test environment above is set
from renar_backend.models import User  # noqa: E402 after the test environment above is set

# Hypothesis fails a test whose examples are slow to make or to run: on a busy PC that measures the load, not the code.
# The third check warns that a fixture isn't remade per example, which the tests that write to the database allow for.
hypothesis_settings.register_profile(
    "renar",
    deadline=None,
    suppress_health_check=[HealthCheck.too_slow, HealthCheck.function_scoped_fixture],
)
hypothesis_settings.load_profile("renar")

# Every registration and sign-in hashes a few times, at about 0.27 s each with bcrypt's real cost: half of the
# suite's time. Its cheapest cost checks the same code.
_REAL_GENSALT = bcrypt.gensalt
bcrypt.gensalt = lambda rounds=4, prefix=b"2b": _REAL_GENSALT(4, prefix)

# Own the schema (an advisory lock held until this process ends) before
# making it, then clear what killed runs left; a run in another window holds
# its own lock and is never touched.
_test_leftovers.take_and_sweep(_PG_BASE_URL, _SCHEMA)
with create_engine(_PG_BASE_URL).begin() as _conn:
    _conn.execute(text(f'CREATE SCHEMA "{_SCHEMA}"'))


def _drop_schema() -> None:
    with create_engine(_PG_BASE_URL).begin() as conn:
        conn.execute(text(f'DROP SCHEMA IF EXISTS "{_SCHEMA}" CASCADE'))


atexit.register(_drop_schema)

PASSWORD = "password123"
ADMIN_CREDS = ("root", "hunter2secret")
# bcrypt's cheapest cost: the suite signs the admin in for many tests
_ADMIN_PASSWORD_HASH = bcrypt.hashpw(ADMIN_CREDS[1].encode(), bcrypt.gensalt(4)).decode()
ADMIN_API_TOKEN = "test-admin-api-token-0123456789"


def _admin_account():
    """The ``root`` account with the ``admin`` role, made on first use."""
    from renar_backend.models import AdminAccount

    with SessionLocal() as db:
        user = db.query(User).filter(User.username == ADMIN_CREDS[0]).first()
        if user is None:
            user = User(
                username=ADMIN_CREDS[0],
                email="root@example.com",
                password_hash=_ADMIN_PASSWORD_HASH,
                email_confirmed=True,
            )
            db.add(user)
            db.flush()
            db.add(AdminAccount(user_id=user.id, role="admin"))
            db.commit()
        return user, db.get(AdminAccount, user.id)


def admin_headers() -> dict[str, str]:
    """Headers carrying a valid session cookie of the ``root`` admin account
    (for helpers that can't take the admin_enabled fixture)."""
    from renar_backend.models import AdminAccount
    from renar_backend.users import admin_session

    user_id = _admin_account()[0].id
    with SessionLocal() as db:  # the fingerprint reads the authenticator's version
        user = db.get(User, user_id)
        token = admin_session.issue_account_session(db.get(AdminAccount, user_id), user)
    return {"Cookie": f"{admin_session.COOKIE_NAME}={token}"}


@pytest.fixture
def admin_enabled():
    """An admin account (``root``) signed in to the panel, and the API token
    scripts use set. Yields headers carrying its session cookie, so a test
    calls the panel with ``headers=admin_enabled``. The sign-in flow itself
    is covered by test_admin_login.py and test_admin_account_login.py.
    """
    settings.admin_api_token = ADMIN_API_TOKEN
    yield admin_headers()
    settings.admin_api_token = ""


def _reset_outside_caches() -> None:
    """The image proxy's per-IP fetch budget and its remembered TMDB 404s; Open
    Library's cached answers and edition lists, and the cover proxy's budget
    and misses (items 73, 76); Wikidata's cached answers (item 75)."""
    from renar_backend.openlibrary import openlibrary_api, openlibrary_http
    from renar_backend.routers import catalog_images
    from renar_backend.tmdb import tmdb_http, watch_providers
    from renar_backend.wikidata import wikidata_http

    wikidata_http._cache.clear()
    tmdb_http._cache.clear()

    catalog_images._fetches.clear()
    catalog_images._missing.clear()
    openlibrary_http._cache.clear()
    openlibrary_api._editions_cache.clear()
    watch_providers._cached = None


def _reset_marks_by_id() -> None:
    """Marks of work going on and of recent attempts, kept in memory by account,
    decision or title id. Ids restart at 1 in every test, so one left behind
    would refuse the next test's own send, import or sign-in."""
    from renar_backend.moderation import decisions
    from renar_backend.routers import catalog_adaptations, imports
    from renar_backend.users import email_confirmation, login_challenge, renar_import, security, tvtime_import

    decisions._claims.clear()
    catalog_adaptations._refreshing.clear()
    imports._claimed_users.clear()
    renar_import._active_users.clear()
    tvtime_import._active_users.clear()
    email_confirmation._resend_attempts.clear()
    login_challenge._spent.clear()
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()


def _reset_process_state() -> None:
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


@pytest.fixture(autouse=True)
def _fresh_db(monkeypatch):
    """Every test starts from an empty schema.

    The pool must be disposed after the drop/create: psycopg3 auto-prepares
    hot statements per connection, and a pooled connection's prepared plans
    reference the OLD table OIDs after recreation ("cached plan must not
    change result type" errors in whatever test runs next).
    """
    from renar_backend.users import export_queue

    # An export an earlier test queued would still read the tables dropped below.
    assert export_queue.drain(timeout=30), "an earlier test's export build never ended"
    Base.metadata.drop_all(engine)
    Base.metadata.create_all(engine)
    engine.dispose()
    _reset_process_state()
    # The admin toggle defaults to on (production). The suite's register() calls
    # expect no Turnstile check, so the seed starts off; test_turnstile.py switches
    # it on. Only the seed: writing the row here would create it before a test's
    # own settings (small rate limits and the like) are in place, and before the
    # bootstrap tests that create it themselves.
    monkeypatch.setattr(settings, "turnstile_enabled", False)
    yield


class _NoNetwork:
    """Stands in for an outside service's httpx client: every request answers
    418 at once (no retry, no wait), which the client maps to "unavailable".
    A test that needs an answer monkeypatches the client's ``get`` itself."""

    def get(self, url, **kwargs):
        return httpx.Response(418, request=httpx.Request("GET", url))

    @contextmanager
    def stream(self, method, url, **kwargs):
        yield httpx.Response(418, request=httpx.Request(method, url))

    def build_request(self, method, url, **kwargs):
        return httpx.Request(method, url, params=kwargs.get("params"), headers=kwargs.get("headers"))

    def send(self, request, **kwargs):
        return httpx.Response(418, request=request)


@pytest.fixture(autouse=True)
def _no_outside_network(monkeypatch):
    """No test reaches Open Library, Wikidata or TMDB from the real network (a
    dev PC may have a TMDB key configured, so TMDB must be stubbed too)."""
    from renar_backend.openlibrary import openlibrary_http
    from renar_backend.routers import _picture_sources
    from renar_backend.tmdb import tmdb_http
    from renar_backend.wikidata import wikidata_http

    monkeypatch.setattr(openlibrary_http, "http_client", _NoNetwork())
    monkeypatch.setattr(openlibrary_http, "image_http_client", _NoNetwork())
    monkeypatch.setattr(wikidata_http, "http_client", _NoNetwork())
    monkeypatch.setattr(tmdb_http, "http_client", _NoNetwork())
    monkeypatch.setattr(_picture_sources, "image_http_client", _NoNetwork())


@pytest.fixture
def client():
    # No context manager on purpose: the lifespan (background episode
    # checker) must not run during tests.
    return TestClient(app)


def _confirm_email(user_id: int) -> None:
    """Most tests aren't about the confirmation flow itself and expect a
    normal, ranking-eligible account — see test_email_confirmation.py for
    the unconfirmed/pending-confirmation paths, which register through the
    API directly instead of calling this."""
    db = SessionLocal()
    try:
        db.get(User, user_id).email_confirmed = True
        db.commit()
    finally:
        db.close()


def register(client: TestClient, username: str = "alice", password: str = PASSWORD) -> dict:
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": username, "email": f"{username}@example.com", "password": password},
    )
    assert r.status_code == 201, r.text
    user = r.json()
    _confirm_email(user["id"])
    user["email_confirmed"] = True
    return user


def login(client: TestClient, username: str = "alice", password: str = PASSWORD) -> dict:
    r = client.post("/auth/login", data={"username": username, "password": password})
    assert r.status_code == 200, r.text
    return {"Authorization": f"Bearer {r.json()['access_token']}"}


def hard_delete(user_id: int) -> None:
    """Immediately purge a user via accounts.delete_account, bypassing the
    self-service DELETE /auth/me grace period (see request_deletion) — for
    tests exercising delete_account's own FK-safe purge cascade, not the
    soft-delete request/cancel/auto-purge flow itself (see
    test_account_deletion.py for that)."""
    from renar_backend.users import accounts

    db = SessionLocal()
    try:
        user = db.get(User, user_id)
        accounts.delete_account(user, db)
    finally:
        db.close()


@pytest.fixture
def make_user(client):
    """Factory: register + login, returns (user dict, auth headers)."""

    def _make(username: str = "alice") -> tuple[dict, dict]:
        user = register(client, username)
        return user, login(client, username)

    return _make


@pytest.fixture
def alice(make_user):
    return make_user("alice")


@pytest.fixture
def bob(make_user):
    return make_user("bob")


# Fixtures shared from helper modules (admin sign-in, phones, authenticators,
# migrations); at the end so the helpers can import this module's PASSWORD and register.
from _admin_account_helpers import ada, clock  # noqa: E402, F401 fixtures, imported last
from _admin_device_helpers import enrolled, issued, pairing  # noqa: E402, F401 fixtures, imported last
from _app_authenticator_helpers import armed, guard_on  # noqa: E402, F401 fixtures, imported last
from _catalog_helpers import fake_tmdb  # noqa: E402, F401 fixtures, imported last
from _migration_helpers import scratch  # noqa: E402, F401 fixtures, imported last
from _openlibrary_helpers import fake_openlibrary  # noqa: E402, F401 fixtures, imported last
