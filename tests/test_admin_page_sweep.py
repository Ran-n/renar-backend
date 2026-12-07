#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:07:43.707950
Revised: 2026/12/07 15:39:15.053188

Sweeps over every admin page: each one a signed-in admin can open carries
the Log out form and the served favicon, so a new page without them fails.
"""

from renar_backend.main import app


def _all_routes():
    """Every route with its full path. FastAPI >= 0.139 keeps an included
    router as one nested entry in ``app.routes``; its effective contexts
    carry the prefixed paths."""
    for route in app.routes:
        if hasattr(route, "effective_route_contexts"):
            yield from route.effective_route_contexts()
        else:
            yield route


def test_every_admin_page_has_logout_button(client, admin_enabled, alice):
    """Every parameterless admin HTML page (plus the per-user ones) carries
    the Log out form; a new page without it fails here."""
    user, _ = alice
    # login, its code step and enrol come before a full session, so they carry no Log out
    skip = {
        "/admin/login",
        "/admin/login/code",
        "/admin/enrol",
        "/admin/logout",
        "/admin/app-releases/{release_id}/download",
    }
    pages = set()
    for route in _all_routes():
        path = route.path
        if not (path == "/admin" or path.startswith("/admin/")) or "GET" not in (route.methods or set()):
            continue
        if path in skip:
            continue
        pages.add(path.replace("{user_id}", str(user["id"])))
    assert "/admin/users" in pages
    params = {"/admin/usage/endpoint": {"method": "GET", "path": "/media"}}
    for path in sorted(pages):
        if "{" in path:
            continue  # other ids (comment, release, ...) have no fixture here
        r = client.get(path, params=params.get(path), headers=admin_enabled)
        if "text/html" not in r.headers.get("content-type", ""):
            continue  # CSV / JSON exports
        assert r.status_code == 200, (path, r.status_code)
        assert 'action="/admin/logout"' in r.text, path


def test_every_admin_page_uses_served_favicon(client, admin_enabled, alice):
    """Every admin HTML page links the same-origin /favicon.ico and none
    still carries a data: icon (which the panel's CSP blocks)."""
    user, _ = alice
    skip = {"/admin/logout", "/admin/app-releases/{release_id}/download"}
    pages = set()
    for route in _all_routes():
        path = route.path
        if not (path == "/admin" or path.startswith("/admin/")) or "GET" not in (route.methods or set()):
            continue
        if path in skip:
            continue
        pages.add(path.replace("{user_id}", str(user["id"])))
    assert {"/admin/login", "/admin/users"} <= pages
    params = {"/admin/usage/endpoint": {"method": "GET", "path": "/media"}}
    checked = 0
    for path in sorted(pages):
        if "{" in path:
            continue
        r = client.get(path, params=params.get(path), headers=admin_enabled)
        if "text/html" not in r.headers.get("content-type", ""):
            continue
        assert r.status_code == 200, (path, r.status_code)
        assert 'href="/favicon.ico"' in r.text, path
        assert "data:image/svg+xml" not in r.text, path
        checked += 1
    assert checked >= 10  # the walk really covered the panel
