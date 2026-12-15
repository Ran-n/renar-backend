#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 10:19:00.957877
Revised: 2026/12/14 04:46:11.361859
"""

from sqlalchemy import Connection, create_engine, event, text
from sqlalchemy.exc import DBAPIError, IntegrityError
from sqlalchemy.orm import DeclarativeBase, Session, SessionTransaction, sessionmaker

from .config import settings

# connect_timeout (seconds, libpq-native) caps how long a *new* connection
# attempt can hang when the DB host is unreachable, so a request fails fast
# with a clear error instead of hanging on the OS TCP timeout. hide_parameters keeps
# the bound values SQLAlchemy sends (password hashes, e-mails, comment text) out of
# the error text it builds. Postgres' own message can still quote a value (a unique
# violation's DETAIL line names the duplicate key), so constraint failures are logged
# through constraint_failure() below, never as the whole error.
engine = create_engine(
    settings.database_url, pool_pre_ping=True, hide_parameters=True, connect_args={"connect_timeout": 5}
)

# Sessions without time limits: background jobs that legitimately run long (imports,
# exports, the account purge and the other periodic tasks, title merges), the server
# commands and the tests. Alembic has its own engine, also without limits.
SessionLocal = sessionmaker(bind=engine, autoflush=False, expire_on_commit=False)

# Sessions of the request handlers: every transaction gets Postgres time limits, so a
# runaway query or a transaction a bug left open can't hold a pooled connection (and its
# locks) until a restart. main.py answers a statement cancelled by them with a 503.
RequestSessionLocal = sessionmaker(bind=engine, autoflush=False, expire_on_commit=False)

_SET_LIMITS = text(
    "SELECT set_config('statement_timeout', :statement, true),"
    " set_config('idle_in_transaction_session_timeout', :idle, true)"
)


@event.listens_for(RequestSessionLocal, "after_begin")
def _limit_request_transaction(session: Session, transaction: SessionTransaction, connection: Connection) -> None:
    # SET LOCAL semantics (is_local = true): the limits end with the transaction, so a
    # pooled connection handed to a background job afterwards carries none of them.
    connection.execute(
        _SET_LIMITS,
        {"statement": f"{settings.db_statement_timeout_s}s", "idle": f"{settings.db_idle_transaction_timeout_s}s"},
    )


class Base(DeclarativeBase):
    pass


# Postgres' SQLSTATE for a unique constraint refusing a duplicate row.
_UNIQUE_VIOLATION = "23505"
# Postgres' SQLSTATE for a foreign key refusing a row whose referenced row is gone.
_FOREIGN_KEY_VIOLATION = "23503"


def is_foreign_key_violation(error: IntegrityError) -> bool:
    """True when `error` is Postgres refusing a row that names a referenced row which no longer exists (a
    target deleted meanwhile). A caller that wants it as an answer checks this before re-raising."""
    return getattr(error.orig, "sqlstate", None) == _FOREIGN_KEY_VIOLATION


def is_unique_violation(error: IntegrityError, constraint: str) -> bool:
    """True only when `error` is Postgres refusing a duplicate on the unique
    constraint named `constraint`. Any other constraint failure is False, and
    the caller re-raises it: a duplicate is the only case that counts as done."""
    orig = error.orig
    diag = getattr(orig, "diag", None)
    return getattr(orig, "sqlstate", None) == _UNIQUE_VIOLATION and getattr(diag, "constraint_name", None) == constraint


def constraint_failure(error: IntegrityError) -> str:
    """The SQLSTATE and constraint name of `error`, for a log line. Postgres' own
    message (its DETAIL line) repeats the refused values, such as an e-mail, so a
    log names the constraint instead of printing the error."""
    orig = error.orig
    diag = getattr(orig, "diag", None)
    return f"sqlstate {getattr(orig, 'sqlstate', None)}, constraint {getattr(diag, 'constraint_name', None)}"


_SUMMARY_CHARS = 200


def error_summary(error: DBAPIError) -> str:
    """The SQLSTATE and the first line of the database's message, for a log line:
    the lines after it (DETAIL, CONTEXT) can quote row values."""
    orig = error.orig
    first = (str(orig).splitlines() or [type(orig).__name__])[0][:_SUMMARY_CHARS]
    return f"sqlstate {getattr(orig, 'sqlstate', None)}: {first}"


def get_db():
    db: Session = RequestSessionLocal()
    try:
        yield db
    finally:
        db.close()
