#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:25:00.317298
Revised: 2026/12/15 15:38:55.790523

What each admin role may open (routers/admin/_roles.py, enforced by
_guard.py): every route under ADMIN_PATH is in the table below, so a new
route without a rule fails here; a moderator gets 403 on every admins-only
route and on any action on an account that holds a role, and sees neither
the tiles nor the buttons it can't use.
"""

import re

import pyotp
import pytest
from _admin_account_helpers import enrol, grant, sign_in
from conftest import register

from renar_backend.main import app
from renar_backend.models import AdminRole

PUBLIC = "public"  # before a full session: sign-in and enrolment
MODERATOR = "moderator"  # admins and moderators
ADMIN = "admin"  # admins only

# Every admin route, and who may open it. Kept apart from _roles.py on
# purpose: a change there must be repeated here to pass.
ROUTES: dict[tuple[str, str], str] = {
    ("GET", "/login"): PUBLIC,
    ("POST", "/login"): PUBLIC,
    ("POST", "/logout"): PUBLIC,
    ("GET", "/login/code"): PUBLIC,
    ("POST", "/login/code"): PUBLIC,
    ("GET", "/enrol"): PUBLIC,
    ("POST", "/enrol"): PUBLIC,
    ("POST", "/devices/pair"): PUBLIC,
    ("POST", "/devices/challenge"): PUBLIC,
    ("POST", "/devices/session"): PUBLIC,
    ("GET", ""): MODERATOR,
    ("GET", "/"): MODERATOR,
    ("GET", "/security"): MODERATOR,
    ("POST", "/security/recovery-codes"): MODERATOR,
    ("GET", "/devices"): MODERATOR,
    ("POST", "/devices/pair-code"): MODERATOR,
    ("POST", "/devices/{device_id}/remove"): MODERATOR,
    ("POST", "/devices/{device_id}/acknowledge"): MODERATOR,
    ("GET", "/comments"): MODERATOR,
    ("POST", "/comments/{comment_id}/delete"): MODERATOR,
    ("POST", "/comments/{comment_id}/dismiss-reports"): MODERATOR,
    ("GET", "/reported-reviews"): MODERATOR,
    ("POST", "/reported-reviews/{review_id}/delete"): MODERATOR,
    ("POST", "/reported-reviews/{review_id}/dismiss"): MODERATOR,
    ("GET", "/reported-users"): MODERATOR,
    ("POST", "/reported-users/{user_id}/dismiss"): MODERATOR,
    ("GET", "/decisions"): MODERATOR,
    ("POST", "/decisions/{decision_id}/resend"): MODERATOR,
    ("GET", "/users"): MODERATOR,
    ("GET", "/users/{user_id}"): MODERATOR,
    ("GET", "/users/{user_id}/endpoints"): MODERATOR,
    ("GET", "/users/{user_id}/library"): MODERATOR,
    ("POST", "/users/{user_id}/ban"): MODERATOR,
    ("POST", "/users/{user_id}/unban"): MODERATOR,
    ("POST", "/users/{user_id}/whitelist-review"): MODERATOR,
    ("POST", "/users/{user_id}/unwhitelist-review"): MODERATOR,
    ("POST", "/users/{user_id}/reset-login-limit"): MODERATOR,
    ("POST", "/users/{user_id}/reset-onboarding"): MODERATOR,
    ("POST", "/users/{user_id}/cancel-deletion"): MODERATOR,
    ("POST", "/users/{user_id}/verify"): MODERATOR,
    ("POST", "/users/{user_id}/unverify"): MODERATOR,
    ("POST", "/users/{user_id}/verify/deny"): MODERATOR,
    ("POST", "/users/{user_id}/delete"): ADMIN,
    ("POST", "/users/{user_id}/edit"): ADMIN,
    ("POST", "/users/{user_id}/password"): ADMIN,
    ("POST", "/users/{user_id}/premium"): ADMIN,
    ("POST", "/users/{user_id}/premium/revoke"): ADMIN,
    ("GET", "/usage"): ADMIN,
    ("GET", "/usage/endpoint"): ADMIN,
    ("GET", "/bans"): ADMIN,
    ("POST", "/bans/{ban_id}/delete"): ADMIN,
    ("GET", "/settings"): ADMIN,
    ("POST", "/settings"): ADMIN,
    ("GET", "/invites"): ADMIN,
    ("POST", "/invites/create"): ADMIN,
    ("POST", "/invites/{code_id}/revoke"): ADMIN,
    ("POST", "/invites/{code_id}/restore"): ADMIN,
    ("POST", "/invites/{code_id}/restore-expiry"): ADMIN,
    ("POST", "/invites/{code_id}/reset-uses"): ADMIN,
    ("POST", "/invites/{code_id}/delete"): ADMIN,
    ("GET", "/periodic-tasks"): ADMIN,
    ("POST", "/periodic-tasks/toggle"): ADMIN,
    ("POST", "/periodic-tasks/interval"): ADMIN,
    ("GET", "/premium"): ADMIN,
    ("POST", "/premium/toggle"): ADMIN,
    ("GET", "/app-releases"): ADMIN,
    ("POST", "/app-releases"): ADMIN,
    ("POST", "/app-releases/{release_id}/delete"): ADMIN,
    ("GET", "/update"): ADMIN,
    ("GET", "/update/status"): ADMIN,
    ("POST", "/update"): ADMIN,
    ("GET", "/legal-notices"): ADMIN,
    ("POST", "/legal-notices/send"): ADMIN,
}


def _admin_routes() -> set[tuple[str, str]]:
    found = set()
    # FastAPI keeps an included router as one nested entry; its effective
    # contexts carry the prefixed paths
    routes = (
        ctx
        for r in app.routes
        for ctx in (r.effective_route_contexts() if hasattr(r, "effective_route_contexts") else [r])
    )
    for route in routes:
        path = getattr(route, "path", "")
        if path != "/admin" and not path.startswith("/admin/"):
            continue
        for method in getattr(route, "methods", None) or ():
            if method != "HEAD":
                found.add((method, path.removeprefix("/admin")))
    return found


def test_every_admin_route_has_a_rule():
    routes = _admin_routes()
    assert routes - ROUTES.keys() == set()  # admin routes without a rule here (and in _roles.py)
    assert ROUTES.keys() - routes == set()  # rules for routes that no longer exist


@pytest.fixture
def moderator(client, clock):
    """Signed in as ``mia``, a moderator; ``target`` is an ordinary account."""
    register(client, "mia")
    grant("mia", AdminRole.moderator)
    enrol_as(client, clock, "mia")
    return register(client, "target")


def enrol_as(client, clock, username: str) -> None:
    assert sign_in(client, username=username).headers["location"] == "/admin/enrol"
    secret = re.search(r'<div class="secret">([A-Z2-7]+)</div>', client.get("/admin/enrol").text).group(1)
    r = client.post("/admin/enrol", data={"code": pyotp.TOTP(secret).at(clock.now)}, follow_redirects=False)
    assert r.status_code == 200


def _concrete(path: str, user_id: int) -> str:
    return "/admin" + path.replace("{user_id}", str(user_id)).replace("{", "").replace("}", "")


@pytest.mark.parametrize(("method", "path"), sorted(k for k, v in ROUTES.items() if v == ADMIN))
def test_a_moderator_is_refused_every_admins_only_route(client, moderator, method, path):
    r = client.request(method, _concrete(path, moderator["id"]), follow_redirects=False)
    assert r.status_code == 403, (method, path, r.status_code)
    assert "Admins only" in r.text


@pytest.mark.parametrize(("method", "path"), sorted(k for k, v in ROUTES.items() if v == MODERATOR))
def test_a_moderator_reaches_every_moderator_route(client, moderator, method, path):
    r = client.request(method, _concrete(path, moderator["id"]), follow_redirects=False)
    assert r.status_code != 403, (method, path)


def test_a_moderator_cannot_act_on_an_account_with_a_role(client, moderator, make_user):
    user, _ = make_user("boss")
    grant("boss", AdminRole.admin)

    r = client.post(f"/admin/users/{user['id']}/ban", data={}, follow_redirects=False)

    assert r.status_code == 403


def test_a_moderator_asking_with_a_superscript_id_gets_a_refusal_not_a_crash(client, moderator):
    """Regression: '²' passes str.isdigit() but int() refuses it, so the role check itself raised (a 500)."""
    r = client.post("/admin/users/%C2%B2/ban", data={}, follow_redirects=False)

    assert r.status_code == 422


def test_a_moderator_cannot_reach_a_role_holder_with_fullwidth_digits(client, moderator):
    """int() reads fullwidth digits, so the role check must too, or a role holder's id slips past it."""
    fullwidth = str(moderator["id"]).translate(str.maketrans("0123456789", "０１２３４５６７８９"))
    r = client.post(f"/admin/users/{fullwidth}/ban", data={}, follow_redirects=False)

    assert r.status_code in (403, 422)
    assert r.status_code != 303


def test_a_moderator_sees_only_its_tiles(client, moderator):
    page = client.get("/admin").text

    assert 'href="/admin/users"' in page and 'href="/admin/comments"' in page and 'href="/admin/security"' in page
    for hidden in ("/admin/settings", "/admin/update", "/admin/usage", "/admin/invites", "/admin/bans"):
        assert f'href="{hidden}"' not in page
    assert '<span class="admin-pill">Moderator</span>' in page


def test_a_moderator_sees_no_admins_only_buttons_on_a_user(client, moderator):
    page = client.get(f"/admin/users/{moderator['id']}").text

    assert f'action="/admin/users/{moderator["id"]}/ban"' in page
    for hidden in ("password", "premium", "edit", "delete"):
        assert f'action="/admin/users/{moderator["id"]}/{hidden}"' not in page


def test_a_moderator_sees_no_buttons_on_an_account_with_a_role(client, moderator, make_user):
    user, _ = make_user("boss")
    grant("boss", AdminRole.admin)

    page = client.get(f"/admin/users/{user['id']}").text

    assert f'action="/admin/users/{user["id"]}/' not in page


def test_an_admin_sees_every_tile_and_button(client, ada, clock, alice):
    user, _ = alice
    enrol(client, clock)

    assert 'href="/admin/settings"' in client.get("/admin").text
    assert f'action="/admin/users/{user["id"]}/password"' in client.get(f"/admin/users/{user['id']}").text


def test_signed_out_admin_routes_are_closed(client, moderator):
    client.cookies.clear()
    for (method, path), who in ROUTES.items():
        if who == PUBLIC:
            continue
        r = client.request(method, _concrete(path, moderator["id"]), follow_redirects=False)
        assert r.status_code in (303, 401), (method, path, r.status_code)
