#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:02.938336
Revised: 2026/12/14 03:43:42.558234

The guess budget's refund gives back the guess it is handed, and no other.
"""

import uuid

import pytest

from renar_backend.users import security
from renar_backend.users.security import authenticator_code_subject, refund_guess, reserve_guess

pytestmark = pytest.mark.regression


@pytest.fixture
def clock(monkeypatch):
    """A clock the test sets: the budget reads time.time, and Windows repeats its values."""
    now = [1_000_000.0]
    monkeypatch.setattr(security.time, "time", lambda: now[0])
    monkeypatch.setattr(security.settings, "abuse_guard_enabled", True)  # the suite runs with the guard off
    return now


@pytest.fixture
def subject():
    subject = authenticator_code_subject(uuid.uuid4().int % 10**9)
    yield subject
    security.reset_login_backoff(subject)


def test_refund_takes_back_its_own_guess_not_a_later_concurrent_one(clock, subject):
    """Regression: refund_guess popped the newest entry, so refunding an early
    guess cost a concurrent request its counted guess."""
    ip = "192.0.2.10"
    clock[0] = 1_000_000.0
    first = reserve_guess(subject, ip)
    clock[0] = 1_000_005.0
    second = reserve_guess(subject, ip)
    assert first is not None and second is not None

    refund_guess(first)

    assert list(security._login_failures_by_key[(subject, ip)]) == [1_000_005.0]
    assert list(security._login_failures_by_account[subject]) == [1_000_005.0]


def test_refund_of_a_guess_already_pruned_leaves_the_others(clock, subject):
    ip = "192.0.2.11"
    first = reserve_guess(subject, ip)
    window = security.site_settings.current().login_backoff_minutes * 60
    clock[0] += window + 1  # the first guess ages out of the budget
    second = reserve_guess(subject, ip)

    refund_guess(first)  # nothing to take back any more

    assert list(security._login_failures_by_key[(subject, ip)]) == [clock[0]]
    refund_guess(second)
    assert not security._login_failures_by_key[(subject, ip)]


def test_refund_of_a_guess_counted_while_the_guard_is_off_does_nothing(clock, subject, monkeypatch):
    ip = "192.0.2.12"
    monkeypatch.setattr(security.settings, "abuse_guard_enabled", False)
    guess = reserve_guess(subject, ip)
    monkeypatch.setattr(security.settings, "abuse_guard_enabled", True)
    kept = reserve_guess(subject, ip)

    refund_guess(guess)

    assert list(security._login_failures_by_key[(subject, ip)]) == [clock[0]]
    assert kept is not None
