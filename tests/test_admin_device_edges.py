#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:14:02.501333
Revised: 2026/12/26 00:42:09.538786

Paired phones at the edges: half a Cloudflare Access token in the settings,
removing a phone that isn't yours, a flood of pending codes, oversized
fields, and a session naming a device that isn't a number.
"""

import pytest
from _admin_device_helpers import paired
from pydantic import ValidationError

from renar_backend.config import Settings
from renar_backend.database import SessionLocal
from renar_backend.models import AdminDevice, User
from renar_backend.users import admin_devices, admin_session


def _ada_id() -> int:
    with SessionLocal() as db:
        return db.query(User).filter_by(username="ada").one().id


# ---------- configuration ----------


@pytest.mark.parametrize(
    "only", [{"cf_access_phone_client_id": "id.access"}, {"cf_access_phone_client_secret": "s3cret"}]
)
def test_half_a_phone_access_token_stops_the_boot(only):
    with pytest.raises(ValidationError, match="CF_ACCESS_PHONE_CLIENT_ID and CF_ACCESS_PHONE_CLIENT_SECRET"):
        Settings(**{"cf_access_phone_client_id": "", "cf_access_phone_client_secret": "", **only})


def test_the_phone_access_token_stays_out_of_reprs():
    loaded = Settings(cf_access_phone_client_id="id.access", cf_access_phone_client_secret="s3cret")
    assert "s3cret" not in repr(loaded) and "id.access" not in repr(loaded)


# ---------- edges ----------


def test_removing_a_phone_that_isnt_yours_changes_nothing(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    with SessionLocal() as db:
        assert not admin_devices.remove(db, _ada_id() + 1, phone.device_id)
    r = client.post("/admin/devices/999999/remove", follow_redirects=False)
    assert r.status_code == 303
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 1


def test_too_many_pending_codes_are_refused(client, ada, monkeypatch):
    monkeypatch.setattr(admin_devices, "_MAX_PENDING", 2)
    with SessionLocal() as db:
        admin_devices.new_pairing_code(db, ada["id"])
        admin_devices.new_pairing_code(db, ada["id"])
        with pytest.raises(admin_devices.DeviceRefused):
            admin_devices.new_pairing_code(db, ada["id"])


def test_an_oversized_field_is_refused_before_decoding():
    with pytest.raises(admin_devices.DeviceRefused):
        admin_devices._unb64("A" * 300, 256)


def test_a_session_naming_a_device_that_isnt_a_number_is_not_a_phone():
    with SessionLocal() as db:
        assert not admin_session._device_belongs(db, "1", 1)
