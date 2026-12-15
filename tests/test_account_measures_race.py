#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.016507
Revised: 2026/12/14 03:43:42.588124

The review-rights restore when another request restored them first: a
duplicate is logged and accepted, any other constraint failure is raised."""

import logging

import pytest
from _race_helpers import commit_elsewhere, fail_commit_adding, hide_selects, unique_violation
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.models import ReviewWhitelist, User
from renar_backend.moderation import account_measures

pytestmark = pytest.mark.regression


def test_a_concurrent_restore_is_logged_and_accepted(alice, caplog):
    user_id = alice[0]["id"]
    with SessionLocal() as db:
        user = db.get(User, user_id)
        commit_elsewhere(ReviewWhitelist(user_id=user_id))  # the other request won
        remove = hide_selects(db, ReviewWhitelist, times=1)  # this one misses its row
        try:
            with caplog.at_level(logging.INFO, logger="renar_backend"):
                account_measures.whitelist_review(db, user)
        finally:
            remove()
    assert f"review rights of user id={user_id} were already restored" in caplog.text
    with SessionLocal() as db:
        assert db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).count() == 1


def test_another_constraint_failure_is_raised(alice):
    with SessionLocal() as db:
        user = db.get(User, alice[0]["id"])
        with (
            fail_commit_adding(ReviewWhitelist, unique_violation("some_other_constraint")),
            pytest.raises(IntegrityError),
        ):
            account_measures.whitelist_review(db, user)
