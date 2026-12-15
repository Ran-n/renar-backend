#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:33:23.319067
Revised: 2026/12/14 04:33:23.319067


A date at the top of the range, with a negative offset, is out of range once
converted to UTC: it is refused as an invalid date (422), not a server error."""

import pytest

from renar_backend.invite_codes import parse_expires_at
from renar_backend.refusal import ActionRefused

pytestmark = pytest.mark.regression


def test_the_last_day_of_the_range_with_a_negative_offset_is_refused():
    """Regression: astimezone(UTC) overflowed past year 9999 and was a 500."""
    with pytest.raises(ActionRefused) as refused:
        parse_expires_at("9999-12-31T23:00:00-05:00")
    assert refused.value.status == 422
    assert refused.value.detail == "Invalid expires_at format"


def test_a_positive_offset_at_the_top_of_the_range_is_still_accepted():
    assert parse_expires_at("9999-12-31T23:00:00+00:00").year == 9999


def test_a_date_without_offset_is_read_as_utc():
    assert parse_expires_at("2030-01-02T03:04:05").utcoffset().total_seconds() == 0
