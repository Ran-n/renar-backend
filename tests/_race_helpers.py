#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 15:35:10.062622
Revised: 2026/12/23 12:54:21.342628

Staging for "another worker inserted it first" branches. They can't be hit
by timing in a single-threaded test, so the competing row is committed from
a second session and this session is made to miss it: `hide_selects` blanks
this session's next SELECTs on one entity. The INSERT, the real
unique-index IntegrityError, the savepoint rollback and the re-query all
still run against real Postgres.
"""

from contextlib import contextmanager
from types import SimpleNamespace

from sqlalchemy import event, false
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from renar_backend.database import SessionLocal


def commit_elsewhere(*rows) -> list[int | None]:
    """Commit rows from a second session, the way a parallel worker would;
    returns their ids (None for a table keyed by something else)."""
    other = SessionLocal()
    try:
        other.add_all(rows)
        other.commit()
        return [getattr(row, "id", None) for row in rows]
    finally:
        other.close()


def hide_selects(session, entity, *, times: int | None, unless=None):
    """Make this session's next `times` SELECTs on `entity` (every one if
    None) come back empty, as if the competing insert hadn't committed yet.
    A SELECT that also reads `unless` is left alone (the admin session check
    reads users with admin_accounts before every panel page).

    `session` may also be a sessionmaker, to reach the session a request
    handler opens itself; the returned callable removes the hook."""
    remaining = [times]

    def _blank(state):
        entities = [d.get("entity") for d in state.statement.column_descriptions] if state.is_select else []
        if entity not in entities or (unless is not None and unless in entities):
            return
        if remaining[0] is not None:
            if remaining[0] <= 0:
                return
            remaining[0] -= 1
        state.statement = state.statement.where(false())

    event.listen(session, "do_orm_execute", _blank)
    return lambda: event.remove(session, "do_orm_execute", _blank)


def integrity_error() -> IntegrityError:
    return IntegrityError("INSERT ...", {}, Exception("duplicate key value violates unique constraint"))


class _UniqueViolation(Exception):
    sqlstate = "23505"

    def __init__(self, constraint: str) -> None:
        super().__init__(f'duplicate key value violates unique constraint "{constraint}"')
        self.diag = SimpleNamespace(constraint_name=constraint)


def unique_violation(constraint: str) -> IntegrityError:
    """What Postgres raises for a duplicate on ``constraint`` (database.is_unique_violation reads it)."""
    return IntegrityError("INSERT ...", {}, _UniqueViolation(constraint))


class _ForeignKeyViolation(_UniqueViolation):
    sqlstate = "23503"


def foreign_key_violation(constraint: str) -> IntegrityError:
    """What Postgres raises when a row names a referenced row that was deleted
    (database.is_foreign_key_violation reads it)."""
    return IntegrityError("INSERT ...", {}, _ForeignKeyViolation(constraint))


def fail_commit_adding(entity, error: Exception):
    """Make the next commit that adds an `entity` row fail with `error`, the way
    a constraint the code didn't expect would. Other commits are left alone."""
    return _fail_adding("before_commit", entity, error)


def fail_flush_adding(entity, error: Exception):
    """fail_commit_adding for a row written with a flush, ahead of the commit."""
    return _fail_adding("before_flush", entity, error)


@contextmanager
def _fail_adding(moment: str, entity, error: Exception):
    def _fail(session, *_flush_args):
        if any(isinstance(row, entity) for row in session.new) and not fired:
            fired.append(True)
            raise error

    fired: list[bool] = []
    event.listen(Session, moment, _fail)
    try:
        yield
    finally:
        event.remove(Session, moment, _fail)
