#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:08.413462
Revised: 2026/12/15 15:39:54.215152

The admin Site Settings form: bounds enforced on the server and shown on the
page, exempt IPs checked without refusing what is already stored, an audit
line per change, and a question before e-mail confirmation is turned off.
"""

import logging
import re

import pytest
from test_fuzz import _ADMIN_SETTINGS_FORM

from renar_backend.database import SessionLocal
from renar_backend.models import SiteSettings
from renar_backend.routers.admin import _settings_form


def _save(client, admin, **changes):
    return client.post(
        "/admin/settings", data={**_ADMIN_SETTINGS_FORM, **changes}, headers=admin, follow_redirects=False
    )


def _stored() -> SiteSettings:
    with SessionLocal() as db:
        return db.get(SiteSettings, 1)


@pytest.mark.parametrize("name", sorted(_settings_form.BOUNDS))
def test_values_outside_the_bounds_are_refused(client, admin_enabled, name):
    low, high = _settings_form.BOUNDS[name]
    for value in (low - 1, high + 1):
        assert _save(client, admin_enabled, **{name: str(value)}).status_code == 422
    assert _save(client, admin_enabled, **{name: str(low)}).status_code == 303
    assert getattr(_stored(), name) == low
    page = client.get("/admin/settings", headers=admin_enabled).text
    assert f'name="{name}" value="{low}" min="{low}" max="{high}"' in page


@pytest.mark.parametrize("address", ["", "nobody", "a b@c.d", "x" * 200 + "@example.com"])
def test_sender_address_must_be_an_address(client, admin_enabled, address):
    assert _save(client, admin_enabled, email_sender_address=address).status_code == 422


def test_new_exempt_ips_must_be_addresses(client, admin_enabled):
    r = _save(client, admin_enabled, exempt_ips="127.0.0.1, router.local")
    assert r.status_code == 422 and "router.local" in r.json()["detail"]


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
        client.post("/admin/settings", data=form, headers=admin_enabled)
    assert "admin=root disabled email confirmation: bulk-confirmed 1 accounts" in caplog.text


def test_turning_confirmation_off_asks_first_and_hints_are_styled(client, admin_enabled):
    page = client.get("/admin/settings", headers=admin_enabled).text
    assert "confirmationToggle.defaultChecked && !confirmationToggle.checked" in page
    assert ".settings-hint {" in page
    assert re.search(r'<input type="checkbox" aria-label="Registration open"[^>]*checked', page)
