#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 10:19:00.957877
Revised: 2026/12/08 21:35:42.538585
"""

from sqlalchemy import create_engine
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import DeclarativeBase, Session, sessionmaker

from .config import settings

# connect_timeout (seconds, libpq-native) caps how long a *new* connection
# attempt can hang when the DB host is unreachable, so a request fails fast
# with a clear error instead of hanging on the OS TCP timeout.
engine = create_engine(settings.database_url, pool_pre_ping=True, connect_args={"connect_timeout": 5})

SessionLocal = sessionmaker(bind=engine, autoflush=False, expire_on_commit=False)


class Base(DeclarativeBase):
    pass


# Postgres' SQLSTATE for a unique constraint refusing a duplicate row.
_UNIQUE_VIOLATION = "23505"


def is_unique_violation(error: IntegrityError, constraint: str) -> bool:
    """True only when `error` is Postgres refusing a duplicate on the unique
    constraint named `constraint`. Any other constraint failure is False, and
    the caller re-raises it: a duplicate is the only case that counts as done."""
    orig = error.orig
    diag = getattr(orig, "diag", None)
    return getattr(orig, "sqlstate", None) == _UNIQUE_VIOLATION and getattr(diag, "constraint_name", None) == constraint


def get_db():
    db: Session = SessionLocal()
    try:
        yield db
    finally:
        db.close()
