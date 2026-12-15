#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.111046
Revised: 2026/12/14 03:43:42.617130

A stored confirmation-code hash that bcrypt can't read refuses the code, and
the refusal is logged rather than silent (users/email_confirmation.py)."""

import logging

import pytest

from renar_backend.users import email_confirmation as ec

pytestmark = pytest.mark.regression


def test_an_unreadable_stored_hash_refuses_the_code_and_logs_why(caplog):
    with caplog.at_level(logging.ERROR, logger="renar_backend"):
        assert ec.verify_code("123456", "not-a-valid-bcrypt-hash") is False
    assert "stored confirmation code hash is unreadable" in caplog.text
    assert "123456" not in caplog.text


def test_a_readable_hash_still_checks_the_code(caplog):
    stored = ec.hash_code("123456")
    with caplog.at_level(logging.ERROR, logger="renar_backend"):
        assert ec.verify_code("123456", stored) is True
        assert ec.verify_code("654321", stored) is False
    assert caplog.text == ""
