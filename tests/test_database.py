#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 21:00:00.000000
Revised: 2026/12/09 00:35:30.743411

database.py's is_unique_violation: which integrity errors count as a duplicate
of one named unique constraint. Only a unique violation on that constraint does;
every other constraint failure, and an error without database details, is not.
"""

from types import SimpleNamespace

import pytest
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal, is_unique_violation
from renar_backend.models import Follow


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


def test_a_real_duplicate_follow_is_a_unique_violation_on_its_constraint(alice, bob):
    """Against real Postgres: the driver's error carries the SQLSTATE and the
    constraint's name, and a foreign-key failure on the same row is not a duplicate."""
    alice_id, bob_id = alice[0]["id"], bob[0]["id"]
    with SessionLocal() as db:
        db.add(Follow(follower_id=alice_id, followed_id=bob_id))
        db.commit()
    with SessionLocal() as db:
        db.add(Follow(follower_id=alice_id, followed_id=bob_id))
        with pytest.raises(IntegrityError) as duplicate:
            db.commit()
    assert is_unique_violation(duplicate.value, "uq_follow_pair")
    assert not is_unique_violation(duplicate.value, "uq_review_whitelist_user_id")
    with SessionLocal() as db:
        db.add(Follow(follower_id=alice_id, followed_id=999999))
        with pytest.raises(IntegrityError) as missing:
            db.commit()
    assert not is_unique_violation(missing.value, "uq_follow_pair")
