#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 15:32:50.760701
Revised: 2026/12/07 15:39:20.181844

Counting the SQL statements a piece of code runs, for the tests that check a
page or an export runs a fixed number of queries however much data there is.
"""

from collections.abc import Iterator
from contextlib import contextmanager

from sqlalchemy import event

from renar_backend.database import engine


@contextmanager
def recorded_queries() -> Iterator[list[str]]:
    """The statements run inside the ``with`` block, collected as they run."""
    statements: list[str] = []

    def record(_conn, _cursor, statement, *_rest) -> None:
        statements.append(statement)

    event.listen(engine, "before_cursor_execute", record)
    try:
        yield statements
    finally:
        event.remove(engine, "before_cursor_execute", record)
