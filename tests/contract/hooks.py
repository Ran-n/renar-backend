#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.462653
Revised: 2026/12/25 13:56:21.462653

The test-only routes the cases need beyond the test server's own `/_itest/...`: states no real route can reach.

All live under `/_contract/` and exist only on the server env.py starts for the contract: nothing under src/ knows
them, and `register` refuses a database that is not a contract run's own. A server under check must offer the same
ones in its test mode (README.md lists them with their answers), because the cases call them over HTTP like any other
step: nothing is written to a database behind the runner's back.

    POST /_contract/reset                      empty database, empty process memory
    GET  /_contract/mail_code                  the confirmation code of the last e-mail the server would have sent
    POST /_contract/site_settings              set fields of the site settings row (JSON object)
    POST /_contract/ban/{username}             suspend an account
    POST /_contract/invite                     make an invite code (max_uses, expires_at as the panel takes them)
    POST /_contract/age_account/{username}     move an account's creation back by `days`
"""

import datetime
import logging
import re
from typing import Annotated

from fastapi import Body, FastAPI, HTTPException

_log = logging.getLogger(__name__)

PREFIX = "/_contract"
# Every route `register` adds, for the test that proves an ordinary server has none of them.
ROUTES = (
    ("POST", f"{PREFIX}/reset"),
    ("GET", f"{PREFIX}/mail_code"),
    ("POST", f"{PREFIX}/site_settings"),
    ("POST", f"{PREFIX}/ban/{{username}}"),
    ("POST", f"{PREFIX}/age_account/{{username}}"),
    ("POST", f"{PREFIX}/invite"),
)
_LOOPBACK = frozenset({"127.0.0.1", "localhost", "::1"})
_THROWAWAY_SCHEMA = re.compile(r"renar_itest_[0-9a-f]{8}")
# How long a reset waits for an export still being built by the scenario before it; it reads the tables dropped.
_PATIENCE_S = 120
_sent_codes: list[str] = []


def _remember_codes() -> None:
    """Keep every confirmation code the server makes: the e-mail is never sent, and only its hash is stored."""
    from renar_backend.users import email_confirmation

    make = email_confirmation.generate_code

    def remembered() -> str:
        code = make()
        _sent_codes.append(code)
        return code

    email_confirmation.generate_code = remembered


def _fresh_tables() -> None:
    """Every table dropped and made again, as tests/conftest.py does before each test (ids start at 1)."""
    from renar_backend.database import Base, engine
    from renar_backend.users import export_queue

    if not export_queue.drain(timeout=_PATIENCE_S):
        raise HTTPException(status_code=503, detail="an export of the scenario before never ended")
    Base.metadata.drop_all(engine)
    Base.metadata.create_all(engine)
    engine.dispose()


def _register_reset(app: FastAPI) -> None:
    from renar_backend import site_settings

    @app.post(f"{PREFIX}/reset", include_in_schema=False)
    def _reset() -> dict:
        import _process_state  # tests/_process_state.py: what the server keeps in memory between requests

        _fresh_tables()
        _process_state.reset()
        _sent_codes.clear()
        site_settings.current()  # readers on the event loop take their snapshot from memory: not the last scenario's
        # The guard keeps its counters inside the middleware object: a new stack starts them at zero.
        app.middleware_stack = None
        return {"ok": True}


def _register_mail(app: FastAPI) -> None:
    @app.get(f"{PREFIX}/mail_code", include_in_schema=False)
    def _mail_code() -> dict:
        return {
            "ok": bool(_sent_codes),
            "code": _sent_codes[-1] if _sent_codes else None,
        }


def _register_settings(app: FastAPI) -> None:
    from renar_backend import site_settings
    from renar_backend.database import SessionLocal

    @app.post(f"{PREFIX}/site_settings", include_in_schema=False)
    def _site_settings(fields: Annotated[dict, Body()]) -> dict:
        with SessionLocal() as db:
            row = site_settings.get_site_settings(db)
            unknown = sorted(name for name in fields if not hasattr(row, name))
            if unknown:
                raise HTTPException(status_code=422, detail=f"no such site settings: {unknown}")
            for name, value in fields.items():
                setattr(row, name, value)
            db.commit()
        site_settings.invalidate()
        site_settings.current()  # the event-loop readers take their snapshot from this cache
        return {"ok": True}


def _register_accounts(app: FastAPI) -> None:
    from renar_backend._test_server import _user_named
    from renar_backend.database import SessionLocal

    @app.post(f"{PREFIX}/ban/{{username}}", include_in_schema=False)
    def _ban(username: str) -> dict:
        with SessionLocal() as db:
            user = _user_named(db, username)
            if user is None:
                return {"ok": False}
            user.banned = True
            user.ban_reason = "banned by admin=contract"
            db.commit()
            return {"ok": True}

    @app.post(f"{PREFIX}/age_account/{{username}}", include_in_schema=False)
    def _age_account(username: str, days: int) -> dict:
        with SessionLocal() as db:
            user = _user_named(db, username)
            if user is None:
                return {"ok": False}
            user.created_at -= datetime.timedelta(days=days)
            db.commit()
            return {"ok": True}


def _register_invites(app: FastAPI) -> None:
    from renar_backend import invite_codes
    from renar_backend.database import SessionLocal

    @app.post(f"{PREFIX}/invite", include_in_schema=False)
    def _invite(max_uses: str | None = None, expires_at: str | None = None) -> dict:
        with SessionLocal() as db:
            made = invite_codes.create(db, max_uses, expires_at, admin="contract")
            return {"ok": True, "id": made.id, "code": made.code}


class NotAThrowawayServer(Exception):
    """The app's database is not a contract run's own, so the routes that empty it are not added."""


def _require_throwaway_database() -> None:
    """Refuse unless the server's connections go to this PC and land in a schema made for one test run."""
    from sqlalchemy import text

    from renar_backend.database import engine

    with engine.connect() as connection:
        schema = connection.execute(text("select current_schema()")).scalar()
    if engine.url.host not in _LOOPBACK or not _THROWAWAY_SCHEMA.fullmatch(schema or ""):
        raise NotAThrowawayServer(f"schema {schema!r} on {engine.url.host!r} is not a throwaway one of this PC")


def register(app: FastAPI) -> None:
    """Add the routes above to the contract server; raises NotAThrowawayServer for any other."""
    _require_throwaway_database()
    before = len(app.routes)
    _remember_codes()
    _register_reset(app)
    _register_mail(app)
    _register_settings(app)
    _register_accounts(app)
    _register_invites(app)
    added = {(method, route.path) for route in app.routes[before:] for method in route.methods}
    if added != set(ROUTES):
        raise RuntimeError(f"ROUTES and the routes added differ: {sorted(added ^ set(ROUTES))}")
    _log.info("contract routes registered under %s", PREFIX)
