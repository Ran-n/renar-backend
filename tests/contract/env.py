#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.371075
Revised: 2026/12/25 13:56:21.371075

Starts today's server inside this process, on a throwaway schema, with nothing real behind it.

It reuses the test server's own start (`renar_backend._test_server`: its environment, schema and fake TMDB, Open
Library and Wikidata), then pins every setting that shapes an answer, so a developer's `.env` never reaches a
recording. Before anything else it refuses a database address that is not a local throwaway one: the recorder drops
and rebuilds every table between scenarios.

Not here: the made-up catalogue (catalogue.py) and the test-only routes the cases use (hooks.py).
"""

import atexit
import logging
import os
import re
import shutil
import sys
import tempfile
import uuid
from pathlib import Path
from urllib.parse import urlsplit

import starting

_log = logging.getLogger(__name__)

TESTS = Path(__file__).resolve().parents[1]
DEFAULT_DATABASE = "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska"  # the suite's scratch account
DATABASE_VARIABLE = "RENAR_TEST_DATABASE_URL"
_LOOPBACK = frozenset({"127.0.0.1", "localhost", "::1"})
# A database that is only ever a scratch one: the suite's own, or one whose name says so.
_THROWAWAY_NAME = re.compile(r"reska|\w*(test|scratch|throwaway)\w*")
PROFILES = ("main", "guarded")

# Every setting of config.py that shapes an answer, at the value the contract is recorded with.
_PINNED = {
    "PGTZ": "UTC",  # libpq's own: answers write moments in the database session's zone, which else is this PC's
    "LOG_LEVEL": "WARNING",
    "ACCESS_TOKEN_EXPIRE_MINUTES": "10080",
    "DB_STATEMENT_TIMEOUT_S": "30",
    "DB_IDLE_TRANSACTION_TIMEOUT_S": "600",
    "CORS_ORIGINS": '["http://localhost:8550", "http://127.0.0.1:8550"]',
    "TVDB_API_KEY": "",
    "TURNSTILE_DEV_HOSTNAMES": "[]",
    "EMAIL_SENDER_ADDRESS": "noreply@example.org",
    "EMAIL_SENDER_NAME": "Renar",
    "CONFIRMATION_CODE_TTL_MINUTES": "15",
    "EMAIL_CONFIRMATION_GRACE_DAYS": "7",
    "UNCONFIRMED_ACCOUNT_CLEANUP_DAYS": "14",
    "CF_ACCESS_PHONE_CLIENT_ID": "",
    "CF_ACCESS_PHONE_CLIENT_SECRET": "",
    "INTERNAL_SERVICE_SECRET": starting.SERVICE_SECRET,
    "UPDATE_RELEASE_URL": "",
    "ENABLE_DOCS": "false",
    "REGISTRATION_OPEN": "true",
    "TURNSTILE_ENABLED": "false",
    "TRUST_PROXY_HEADERS": "false",
    "TMDB_DB_CACHE_HOURS": "24",
    "RATE_LIMIT_PER_MINUTE": "600",
    "FLOOD_BAN_PER_MINUTE": "2000",
    "AUTH_RATE_LIMIT_PER_MINUTE": "30",
    "REGISTER_PER_HOUR_PER_IP": "20",
    "USERNAME_CHECK_PER_MINUTE": "60",
    "LOGIN_BACKOFF_THRESHOLD": "5",
    "LOGIN_BACKOFF_ACCOUNT_THRESHOLD": "30",
    "LOGIN_BACKOFF_MINUTES": "15",
    "PROBE_BAN_THRESHOLD": "12",
    "PROBE_WINDOW_MINUTES": "10",
    "BAN_MINUTES": "60",
    "STRIKE_BAN_THRESHOLD": "5",
}
# The guard is the only difference between the two profiles. With it on, nobody is exempt: a check runs from
# this PC, and the default exemption of 127.0.0.1 would switch every limit off for it.
_BY_PROFILE = {
    "main": {"ABUSE_GUARD_ENABLED": "false", "EXEMPT_IPS": '["127.0.0.1", "::1"]'},
    "guarded": {"ABUSE_GUARD_ENABLED": "true", "EXEMPT_IPS": "[]"},
}


class NotThrowaway(Exception):
    """The database address is not one this tool may empty; the message says why."""


def database_address() -> str:
    """The database the recorder may use: the suite's scratch one, or `RENAR_TEST_DATABASE_URL`.

    Raises NotThrowaway unless it is on this PC and named as a scratch database, because every table in the
    recorder's schema is dropped again and again.
    """
    address = os.environ.get(DATABASE_VARIABLE, DEFAULT_DATABASE)
    parts = urlsplit(address)
    if parts.hostname not in _LOOPBACK:
        raise NotThrowaway(f"the database host must be this PC (127.0.0.1, localhost or ::1), not {parts.hostname!r}")
    name = parts.path.lstrip("/")
    if not _THROWAWAY_NAME.fullmatch(name):
        raise NotThrowaway(f"the database {name!r} is not named as a scratch one (reska, or *test*, *scratch*)")
    if parts.query:
        raise NotThrowaway("the database address must carry no options: the recorder adds its own schema")
    return address


def _pin_settings(profile: str) -> None:
    """Fix every answer-shaping setting in the environment, which wins over `.env` (config.py)."""
    os.environ.update(_PINNED)
    os.environ.update(_BY_PROFILE[profile])


def _cheap_password_hashes() -> None:
    """bcrypt at its cheapest cost, as tests/conftest.py does: no answer shows a hash, and every scenario signs
    several accounts in."""
    import bcrypt

    real = bcrypt.gensalt
    bcrypt.gensalt = lambda rounds=4, prefix=b"2b": real(4, prefix)


def _refuse_real_requests() -> None:
    """Every HTTP request of this process to anywhere but this PC answers 418 and is never sent.

    The fakes replace the clients of TMDB, Open Library and Wikidata; this closes the rest (TheTVDB, Turnstile, the
    mailer, the update feeds), clients made later included, so a mistake in a case can never fetch anything.
    """
    import httpx

    send = httpx.HTTPTransport.handle_request

    def refuse(transport: httpx.HTTPTransport, request: httpx.Request) -> httpx.Response:
        if request.url.host in _LOOPBACK:  # the recorder's own requests to the server
            return send(transport, request)
        _log.warning("refused a request to %s: the contract server reaches nothing", request.url.host)
        return httpx.Response(418, request=request)

    httpx.HTTPTransport.handle_request = refuse


def _require_own_schema(engine, schema: str) -> None:
    """Stop before any table is made unless the server's connections land in the schema made a moment ago."""
    from sqlalchemy import text

    with engine.connect() as connection:
        found = connection.execute(text("select current_schema()")).scalar()
    if found != schema:
        raise NotThrowaway(f"the server's connections use schema {found!r}, not the throwaway {schema!r}")


def boot(profile: str):
    """Today's app, ready to answer in this process: fresh schema, fake outside services, test-only routes.

    Returns the FastAPI app. The schema and the media folder are removed when the process ends.
    """
    address = database_address()
    os.environ["ITEST_FAKE_TMDB"] = "1"
    os.environ["ITEST_ADMIN_API_TOKEN"] = starting.ADMIN_API_TOKEN
    sys.path.insert(0, str(TESTS))  # hooks.py resets the process as the suite does (_process_state.py)
    from renar_backend import _test_server

    if address != _test_server._PG_BASE_URL:
        raise NotThrowaway("the test server reads another database address than the one checked")
    schema = f"renar_itest_{uuid.uuid4().hex[:8]}"  # the prefix _test_leftovers.py sweeps after a killed run
    media = Path(tempfile.mkdtemp(prefix="renar-itest-"))
    atexit.register(shutil.rmtree, media, ignore_errors=True)
    _test_server._set_env(schema, media)
    _pin_settings(profile)
    _cheap_password_hashes()
    return _start(_test_server, address, schema)


def _start(test_server, address: str, schema: str):
    """Make the schema and its tables and hand back the app with the test-only routes on it."""
    from renar_backend import _test_leftovers

    _test_leftovers.take_and_sweep(address, schema)
    test_server._create_schema(schema)
    atexit.register(test_server._drop_schema, schema)
    test_server._install_fake_upstreams()  # before the app loads: its modules bind the clients by name

    import catalogue
    import hooks

    from renar_backend.database import Base, engine
    from renar_backend.main import app

    catalogue.install()
    _refuse_real_requests()
    _require_own_schema(engine, schema)
    Base.metadata.create_all(engine)
    engine.dispose()  # as tests/conftest.py: prepared plans must not outlive the tables they were made for
    test_server._register_test_routes(app, schema)
    hooks.register(app)
    _log.info(
        "contract server ready on schema %s (%s profile)",
        schema,
        os.environ["ABUSE_GUARD_ENABLED"],
    )
    return app
