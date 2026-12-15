#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:34:00.323570
Revised: 2026/12/10 03:56:46.717317

The own-account pages built on _panel_ui.py: the recovery codes page (copy,
download, print, a tick before "I saved them"), the Security page's meter
and low-codes warning, the Phones page's empty state and pairing steps, the
pairing QR's countdown, and Legal notices' folding per-language previews.
"""

import pytest
from _admin_account_helpers import enrol

from renar_backend.database import SessionLocal
from renar_backend.models import AuthenticatorRecoveryCode
from renar_backend.routers.admin import _panel_ui
from renar_backend.routers.admin.security import codes_page

pytestmark = pytest.mark.regression


def test_the_codes_page_numbers_every_code_and_offers_copy_download_print():
    page = codes_page(["aaaa-bbbb-cccc", "dddd-eeee-ffff"])
    assert '<li><span class="rc-n">1</span><span>aaaa-bbbb-cccc</span></li>' in page
    assert '<li><span class="rc-n">2</span><span>dddd-eeee-ffff</span></li>' in page
    for control in ('id="rc-copy"', 'id="rc-download"', 'id="rc-print"', 'class="rc-ack"', "I saved them"):
        assert control in page
    assert "navigator.clipboard.writeText" in page and "renar-recovery-codes.txt" in page
    # "I saved them" stays greyed out until the box is ticked
    assert ".pu-body:has(.rc-ack input:not(:checked)) .rc-done" in page
    assert page.count("<script>") == 1 and page.index("<script>") > page.index('id="rc-print"')


def test_the_codes_page_escapes_its_next_path():
    assert 'href="/admin?a=1&amp;b=&lt;x&gt;"' in codes_page(["aaaa-bbbb-cccc"], next_path="/admin?a=1&b=<x>")


def test_the_security_page_shows_a_full_meter_then_warns_when_codes_run_low(client, ada, clock):
    enrol(client, clock)
    page = client.get("/admin/security").text
    assert 'aria-label="10 of 10 left"' in page and 'style="width:100%"' in page
    assert "running low" not in page
    assert "uv run admin-reset-totp ada" in page
    with SessionLocal() as db:
        for row in db.query(AuthenticatorRecoveryCode).limit(8):
            db.delete(row)
        db.commit()
    low = client.get("/admin/security").text
    assert 'class="pu-meter low"' in low and "You are running low: make new codes now." in low
    used = client.get("/admin/security?used=1").text
    assert "You signed in with a recovery code. 2 left." in used and "running low" not in used


def test_the_phones_page_shows_an_empty_state_and_the_pairing_steps(client, ada, clock):
    enrol(client, clock)
    page = client.get("/admin/devices").text
    assert 'class="pu-empty"' in page and "No phone is paired with your account." in page
    assert '<span class="pill">0 of 5</span>' in page
    assert page.count("<li>") == 3 and 'class="pu-steps"' in page


def test_the_pairing_qr_counts_down(client, ada, clock):
    totp = enrol(client, clock)[0]
    clock.tick()
    page = client.post("/admin/devices/pair-code", data={"code": totp.at(clock.now)}).text
    assert 'class="pu-qr"' in page and 'class="pair-countdown"' in page and "Expires in 5:00" in page
    assert page.index("<script>") > page.index('class="pair-countdown"')


def test_legal_notice_previews_fold_per_language_with_the_first_open(client, admin_enabled):
    page = client.get("/admin/legal-notices", headers=admin_enabled).text
    assert page.count('<details class="ln-lang"') >= 2
    assert page.count('<details class="ln-lang" open>') == 1
    assert "Accounts to tell" in page and "E-mails due" in page


def test_the_helpers_render_nothing_for_empty_text():
    assert _panel_ui.notice("") == ""
    assert _panel_ui.error(None) == ""
    assert _panel_ui.error("<b>x</b>") == '<div class="pu-error" role="alert">&lt;b&gt;x&lt;/b&gt;</div>'
    assert '<span class="pill">' not in _panel_ui.card("T", "body")
