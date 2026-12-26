#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:08.413462
Revised: 2026/12/26 03:30:40.601085

The admin Site Settings form: bounds enforced on the server and shown on the
page, exempt IPs checked without refusing what is already stored, an audit
line per change, and a question before e-mail confirmation is turned off.
"""

import logging
import re

import pytest
from _settings_helpers import loaded_now
from test_fuzz import _ADMIN_SETTINGS_FORM

from renar_backend.database import SessionLocal
from renar_backend.models import SiteSettings
from renar_backend.routers.admin import _settings_form


def _save(client, admin, **changes):
    return client.post(
        "/admin/settings",
        data={**_ADMIN_SETTINGS_FORM, **loaded_now(), **changes},
        headers=admin,
        follow_redirects=False,
    )


def _stored() -> SiteSettings:
    with SessionLocal() as db:
        return db.get(SiteSettings, 1)


@pytest.mark.parametrize("name", sorted(_settings_form.BOUNDS))
def test_values_outside_the_bounds_are_refused(client, admin_enabled, name):
    low, high = _settings_form.BOUNDS[name]
    assert _save(client, admin_enabled, rate_limit_per_minute="60").status_code == 303  # below any flood ban
    rest = {"rate_limit_per_minute": "60"}
    for value in (low - 1, high + 1):
        assert _save(client, admin_enabled, **{**rest, name: str(value)}).status_code == 422
    assert _save(client, admin_enabled, **{**rest, name: str(low)}).status_code == 303
    assert getattr(_stored(), name) == low
    page = client.get("/admin/settings", headers=admin_enabled).text
    assert f'name="{name}" value="{low}" min="{low}" max="{high}"' in page


def _store(**values) -> None:
    with SessionLocal() as db:
        for name, value in values.items():
            setattr(db.get(SiteSettings, 1), name, value)
        db.commit()


def test_a_value_stored_below_its_minimum_stops_neither_the_page_nor_a_save(client, admin_enabled):
    _save(client, admin_enabled)
    low = {"rate_limit_per_minute": 2, "flood_ban_per_minute": 2, "probe_ban_threshold": 1}
    _store(**low)
    stored = {name: str(value) for name, value in low.items()}

    page = client.get("/admin/settings", headers=admin_enabled).text
    assert 'name="probe_ban_threshold" value="1" min="1"' in page
    assert _save(client, admin_enabled, **stored, ban_minutes="61").status_code == 303
    assert (_stored().ban_minutes, _stored().probe_ban_threshold) == (61, 1)

    r = _save(client, admin_enabled, **{**stored, "probe_ban_threshold": "2"})
    assert r.status_code == 422 and "Nothing was saved. probe_ban_threshold: the lowest value is 5" in r.text
    assert 'name="probe_ban_threshold" value="1"' in r.text  # the page itself, as the settings are stored


@pytest.mark.parametrize("change", [{"flood_ban_per_minute": "600"}, {"rate_limit_per_minute": "2000"}])
def test_the_flood_ban_must_be_above_the_soft_limit(client, admin_enabled, change):
    r = _save(client, admin_enabled, **change)
    assert r.status_code == 422 and "must be above rate_limit_per_minute" in r.text


def test_two_admins_do_not_undo_each_others_change(client, admin_enabled):
    _save(client, admin_enabled)
    page = client.get("/admin/settings", headers=admin_enabled).text
    first = {"loaded": re.search(r'name="loaded" value="(\w+)"', page).group(1)}
    assert first == loaded_now()
    assert _save(client, admin_enabled, ban_minutes="45").status_code == 303

    r = _save(client, admin_enabled, **first, strike_ban_threshold="7")

    assert r.status_code == 409 and "Nothing was saved. The settings changed after you opened the page." in r.text
    assert f'name="loaded" value="{loaded_now()["loaded"]}"' in r.text  # what it shows now can be changed and saved
    assert (_stored().ban_minutes, _stored().strike_ban_threshold) == (45, 5)
    assert _save(client, admin_enabled, loaded="", strike_ban_threshold="7").status_code == 409


def test_the_same_save_sent_twice_is_no_conflict(client, admin_enabled):
    _save(client, admin_enabled)
    first = loaded_now()
    for _ in range(2):
        assert _save(client, admin_enabled, **first, ban_minutes="45").status_code == 303
    assert _stored().ban_minutes == 45


def test_the_page_warns_about_the_proxy_setting_both_ways(client, admin_enabled):
    page = client.get("/admin/settings", headers=admin_enabled).text
    assert "turning this on lets anyone spoof their IP" in " ".join(page.split())
    assert "turning this off makes every visitor count as the proxy's one IP" in " ".join(page.split())


@pytest.mark.parametrize("address", ["", "nobody", "a b@c.d", "x" * 200 + "@example.com"])
def test_sender_address_must_be_an_address(client, admin_enabled, address):
    assert _save(client, admin_enabled, email_sender_address=address).status_code == 422


def test_new_exempt_ips_must_be_addresses(client, admin_enabled):
    r = _save(client, admin_enabled, exempt_ips="127.0.0.1, router.local")
    assert r.status_code == 422 and "router.local" in r.text


@pytest.mark.parametrize("host", ["localhost:8000", "dev.renar.app/x", "bad host", "x" * 254])
def test_turnstile_dev_hostnames_must_be_host_names(client, admin_enabled, host):
    """Regression: the hostnames were stored with no check; a port or path could never match a Host header."""
    assert _save(client, admin_enabled, turnstile_dev_hostnames=host).status_code == 422
    assert _stored().turnstile_dev_hostnames == []


def test_turnstile_dev_hostnames_are_stored_as_typed(client, admin_enabled):
    assert _save(client, admin_enabled, turnstile_dev_hostnames="api.dev.renar.app, localhost").status_code == 303
    assert _stored().turnstile_dev_hostnames == ["api.dev.renar.app", "localhost"]


def test_new_exempt_ips_are_stored_in_the_form_they_are_compared_in(client, admin_enabled):
    _save(client, admin_enabled, exempt_ips="2001:DB8::0001")
    assert _stored().exempt_ips == ["2001:db8::1"]


def test_an_old_odd_exempt_entry_still_loads_and_saves(client, admin_enabled):
    _save(client, admin_enabled)
    with SessionLocal() as db:
        db.get(SiteSettings, 1).exempt_ips = ["testclient"]
        db.commit()
    assert 'data-value="testclient"' in client.get("/admin/settings", headers=admin_enabled).text
    assert _save(client, admin_enabled, exempt_ips="testclient, 127.0.0.1", ban_minutes="61").status_code == 303
    assert _stored().exempt_ips == ["testclient", "127.0.0.1"]


def test_every_change_leaves_one_audit_line(client, admin_enabled, caplog):
    _save(client, admin_enabled)
    assert _stored().exempt_ips == [] and _stored().turnstile_dev_hostnames == []
    caplog.clear()
    with caplog.at_level(logging.INFO, logger=_settings_form.__name__):
        _save(client, admin_enabled, trust_proxy_headers="1", exempt_ips="127.0.0.1")
    lines = [r.getMessage() for r in caplog.records if r.name == _settings_form.__name__]
    assert lines == [
        "admin=root changed site setting trust_proxy_headers: False -> True",
        "admin=root changed site setting exempt_ips: [] -> ['127.0.0.1']",
    ]


def test_bulk_confirmation_names_the_admin(client, admin_enabled, alice, caplog):
    from renar_backend.models import User

    with SessionLocal() as db:
        db.get(User, alice[0]["id"]).email_confirmed = False
        db.commit()
    _save(client, admin_enabled)
    form = {k: v for k, v in _ADMIN_SETTINGS_FORM.items() if k != "email_confirmation_enabled"}
    with caplog.at_level(logging.INFO, logger="renar_backend.routers.admin.settings"):
        client.post("/admin/settings", data={**form, **loaded_now()}, headers=admin_enabled)
    assert "admin=root disabled email confirmation: bulk-confirmed 1 accounts" in caplog.text


def test_turning_confirmation_off_asks_first_and_hints_are_styled(client, admin_enabled):
    page = client.get("/admin/settings", headers=admin_enabled).text
    assert "confirmationToggle.defaultChecked && !confirmationToggle.checked" in page
    assert ".settings-hint {" in page
    assert re.search(r'<input type="checkbox" aria-label="Registration open"[^>]*checked', page)
