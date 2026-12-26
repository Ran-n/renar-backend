#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:46.077944
Revised: 2026/12/26 00:42:09.594126

Phones paired with admin accounts (users/admin_devices.py and the Phones
page): pairing with a one-use code from a fully signed-in session, signing
in with the phone's key, the page, the dashboard notice and the logs.
"""

import logging

from _admin_account_helpers import sign_in, strikes
from _admin_device_helpers import Phone, pair, pair_code, paired, phone_sign_in, refused

from renar_backend.database import SessionLocal
from renar_backend.models import AdminDevice, User
from renar_backend.routers.admin import devices as devices_router
from renar_backend.users import admin_devices

# ---------- pairing and signing in ----------


def test_a_paired_phone_signs_in_and_opens_the_panel(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)

    r = phone_sign_in(client, phone)

    assert r.status_code == 200 and r.json() == {"ok": True}
    assert client.get("/admin/", follow_redirects=False).status_code == 200
    with SessionLocal() as db:
        device = db.get(AdminDevice, phone.device_id)
        assert device.name == "Pixel" and device.last_used_at is not None


def test_the_phones_page_lists_and_removes_phones(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing, name="<b>Pixel</b>")
    page = client.get("/admin/devices").text
    assert "&lt;b&gt;Pixel&lt;/b&gt;" in page and "<b>Pixel" not in page

    client.post(f"/admin/devices/{phone.device_id}/remove")

    assert "No phone is paired" in client.get("/admin/devices").text
    assert refused(phone_sign_in(client, phone))


def test_the_qr_code_holds_the_server_and_the_access_token(client, enrolled, clock, issued, monkeypatch):
    monkeypatch.setattr(devices_router.settings, "cf_access_phone_client_id", "id.access")
    monkeypatch.setattr(devices_router.settings, "cf_access_phone_client_secret", "s3cret")
    payloads = []
    monkeypatch.setattr(devices_router, "qr_payload", lambda *a: payloads.append(_qr(*a)) or payloads[-1])

    pair_code(client, enrolled, clock, issued=issued)

    assert payloads == [
        {
            "v": 1,
            "server": "http://testserver/admin",
            "code": issued[-1],
            "cf_client_id": "id.access",
            "cf_client_secret": "s3cret",
        }
    ]


_qr = devices_router.qr_payload


def test_pairing_needs_a_current_authenticator_code(client, enrolled, clock, issued):
    # a signed-in admin's slip: refused, but never an abuse strike (tests/test_admin_reauth.py)
    before = strikes()
    r = client.post("/admin/devices/pair-code", data={"code": "000000"})
    assert r.status_code == 401 and not issued and strikes() == before


def test_a_new_phone_shows_on_the_dashboard_for_a_week(client, enrolled, clock, issued, pairing):
    paired(client, pairing, name="Pixel 9")
    assert "New phone paired: Pixel 9" in client.get("/admin/").text

    with SessionLocal() as db:
        for device in db.query(AdminDevice):
            device.created_at = device.created_at.replace(year=device.created_at.year - 1)
        db.commit()
    assert "New phone paired" not in client.get("/admin/").text


def test_it_was_me_hides_the_new_phone_notice_for_good(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing, name="Pixel 9")
    dashboard = client.get("/admin/").text
    assert "New phone paired: Pixel 9" in dashboard
    assert f'action="/admin/devices/{phone.device_id}/acknowledge"' in dashboard and "It was me" in dashboard

    r = client.post(f"/admin/devices/{phone.device_id}/acknowledge", follow_redirects=False)

    assert (r.status_code, r.headers["location"]) == (303, "/admin/")
    assert "New phone paired" not in client.get("/admin/").text
    with SessionLocal() as db:
        assert db.get(AdminDevice, phone.device_id).acknowledged_at is not None
    assert "Pixel 9" in client.get("/admin/devices").text  # still paired, only the notice is gone


def test_each_new_phone_is_confirmed_on_its_own(client, enrolled, clock, issued, pairing):
    first = paired(client, pairing, name="Pixel")
    paired(client, pairing, name="Tablet")

    client.post(f"/admin/devices/{first.device_id}/acknowledge")

    dashboard = client.get("/admin/").text
    assert "New phone paired: Tablet" in dashboard and "New phone paired: Pixel" not in dashboard


def test_a_phone_session_confirms_a_new_phone_only_with_a_code(client, enrolled, clock, issued, pairing):
    """A phone someone else paired can't hide its own notice."""
    phone = paired(client, pairing, name="Pixel 9")
    assert 'name="code"' not in client.get("/admin/").text  # password and code typed already: just the button
    assert phone_sign_in(client, phone).status_code == 200
    path = f"/admin/devices/{phone.device_id}/acknowledge"

    dashboard = client.get("/admin/").text
    assert "New phone paired: Pixel 9" in dashboard and "It was me" in dashboard and 'name="code"' in dashboard
    for data in ({}, {"code": "000000"}):
        r = client.post(path, data=data, follow_redirects=False)
        assert r.status_code == 401 and "Wrong code" in r.text
    with SessionLocal() as db:
        assert db.get(AdminDevice, phone.device_id).acknowledged_at is None

    clock.tick()
    r = client.post(path, data={"code": enrolled.at(clock.now)}, follow_redirects=False)

    assert r.status_code == 303 and "New phone paired" not in client.get("/admin/").text


def test_only_the_owner_confirms_a_phone(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    with SessionLocal() as db:
        owner = db.get(AdminDevice, phone.device_id).user_id
        assert admin_devices.acknowledge(db, owner + 1000, phone.device_id) is False
        assert admin_devices.acknowledge(db, owner, phone.device_id) is True
        assert admin_devices.acknowledge(db, owner, phone.device_id) is False  # already confirmed
        db.commit()


def test_an_account_pairs_at_most_five_phones(client, enrolled, clock, issued, pairing):
    for n in range(admin_devices.MAX_DEVICES):
        paired(client, pairing, name=f"Phone {n}")
    assert "the most one account can pair" in client.get("/admin/devices").text

    with SessionLocal() as db:  # a code from before the fifth phone
        code = admin_devices.new_pairing_code(db, db.query(User).filter_by(username="ada").one().id)
    assert refused(pair(client, Phone(), code))


# ---------- logs ----------


def test_nothing_secret_reaches_the_logs(client, enrolled, clock, issued, caplog, monkeypatch, pairing):
    monkeypatch.setattr(devices_router.settings, "cf_access_phone_client_secret", "s3cret-in-qr")
    monkeypatch.setattr(devices_router.settings, "cf_access_phone_client_id", "id.access")
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        phone = paired(client, pairing)
        phone_sign_in(client, phone)
        refused(pair(client, Phone(), issued[-1]))
    for secret in (issued[-1], phone.public_key(), "s3cret-in-qr"):
        assert secret not in caplog.text
    assert "paired a phone" in caplog.text and "signed in with phone" in caplog.text


def test_signing_in_again_with_the_password_still_works(client, enrolled, clock):
    client.cookies.clear()
    clock.tick()
    assert sign_in(client, code=enrolled.at(clock.now)).status_code == 303


def test_confirming_a_phone_that_is_not_there_changes_nothing(client, enrolled, clock, issued, pairing):
    r = client.post("/admin/devices/999999/acknowledge", follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/")


def test_a_full_pairing_store_is_a_page_saying_so_not_a_500(client, enrolled, clock, monkeypatch):
    def full(db, user_id: int) -> str:
        raise admin_devices.DeviceRefused("too many pending codes")

    monkeypatch.setattr(admin_devices, "new_pairing_code", full)
    clock.tick()
    r = client.post("/admin/devices/pair-code", data={"code": enrolled.at(clock.now)})
    assert r.status_code == 503 and "Too many pairings are waiting" in r.text
