#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 10:15:47.558052
Revised: 2026/12/09 10:41:11.333280

Migration d4e7a1c09b52 (admin_devices.acknowledged_at): phones paired before
it start unconfirmed, so the dashboard still names a pairing from the last
week; downgrade drops the column and upgrade adds it back empty.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "ebf19d9add86"
_AFTER = "d4e7a1c09b52"


def test_paired_phones_start_unconfirmed_and_downgrade_drops_the_column(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="ada", email="ada@example.com", password_hash="x")
    scratch.insert("admin_accounts", user_id=user_id, role="admin")
    device_id = scratch.insert(
        "admin_devices", user_id=user_id, name="Pixel", public_key=b"k", created_at=datetime.now(UTC)
    )

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT acknowledged_at FROM admin_devices WHERE id = :d", d=device_id) == [None]

    scratch.migrate("downgrade", _BEFORE)
    assert "acknowledged_at" not in scratch.columns("admin_devices")
    assert scratch.scalars("SELECT name FROM admin_devices") == ["Pixel"]

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT acknowledged_at FROM admin_devices") == [None]
