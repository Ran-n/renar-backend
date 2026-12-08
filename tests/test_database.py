#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 21:00:00.000000
Revised: 2026/12/08 21:35:42.345136

database.py's is_unique_violation: which integrity errors count as a duplicate
of one named unique constraint. Only a unique violation on that constraint does;
every other constraint failure, and an error without database details, is not.
"""

from types import SimpleNamespace

import pytest
from sqlalchemy.exc import IntegrityError

from renar_backend.database import is_unique_violation


def _database_error(sqlstate: str | None, constraint: str | None) -> IntegrityError:
    orig = SimpleNamespace(sqlstate=sqlstate, diag=SimpleNamespace(constraint_name=constraint))
    return IntegrityError("INSERT ...", {}, orig)


@pytest.mark.parametrize(
    ("sqlstate", "constraint", "expected"),
    [
        ("23505", "uq_follow_pair", True),
        ("23505", "uq_review_whitelist_user_id", False),
        ("23503", "uq_follow_pair", False),
        (None, "uq_follow_pair", False),
    ],
)
def test_only_a_unique_violation_on_the_named_constraint_is_a_duplicate(sqlstate, constraint, expected):
    assert is_unique_violation(_database_error(sqlstate, constraint), "uq_follow_pair") is expected


def test_an_error_without_database_details_is_not_a_duplicate():
    assert not is_unique_violation(IntegrityError("INSERT ...", {}, Exception("boom")), "uq_follow_pair")
