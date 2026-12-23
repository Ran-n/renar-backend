#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:49:42.310308
Revised: 2026/12/23 13:11:12.752213

Every admin panel action has a server command (docs/design-decisions.md,
"Every panel action has a command"): each POST route of the panel is mapped
to the ``uv run`` command that calls the same function, or listed as having
none on purpose with the reason. A new route in neither list fails here, as
does a stale entry or a command missing from ``[project.scripts]``. Every
admin command answers ``--help`` through its entry point.
"""

import importlib
import sys
import tomllib
from pathlib import Path

import pytest

from renar_backend.main import app
from renar_backend.routers.admin._html import _P

_ROOT = Path(__file__).resolve().parent.parent
_SCRIPTS = tomllib.loads((_ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["scripts"]
_ADMIN_MODULES = {
    "admin_cli",
    "user_cli",
    "user_status_cli",
    "moderation_cli",
    "report_cli",
    "invite_cli",
    "site_cli",
    "release_cli",
    "tester_cli",
}

# panel POST route (under the admin path) -> the command that calls the same function
COMMANDS = {
    "/users/{user_id}/delete": "user-delete",
    "/users/{user_id}/edit": "user-edit",
    "/users/{user_id}/cancel-deletion": "user-cancel-deletion",
    "/users/{user_id}/reset-onboarding": "user-reset-onboarding",
    "/users/{user_id}/verify": "user-verify",
    "/users/{user_id}/unverify": "user-unverify",
    "/users/{user_id}/verify/deny": "user-verify-deny",
    "/users/{user_id}/premium": "user-premium",
    "/users/{user_id}/premium/revoke": "user-premium",
    "/users/{user_id}/ban": "user-ban",
    "/users/{user_id}/unban": "user-unban",
    "/users/{user_id}/whitelist-review": "user-review-whitelist",
    "/users/{user_id}/unwhitelist-review": "user-review-unwhitelist",
    "/comments/{comment_id}/delete": "comment-delete",
    "/comments/{comment_id}/dismiss-reports": "comment-dismiss",
    "/reported-reviews/{review_id}/delete": "review-delete",
    "/reported-reviews/{review_id}/dismiss": "review-dismiss",
    "/reported-users/{user_id}/dismiss": "profile-dismiss",
    "/decisions/{decision_id}/resend": "decision-resend",
    "/bans/{ban_id}/delete": "admin-unban",
    "/invites/create": "invite-create",
    "/invites/{code_id}/revoke": "invite-revoke",
    "/invites/{code_id}/restore": "invite-restore",
    "/invites/{code_id}/restore-expiry": "invite-restore-expiry",
    "/invites/{code_id}/reset-uses": "invite-reset-uses",
    "/invites/{code_id}/delete": "invite-delete",
    "/settings": "site-setting",
    "/periodic-tasks/toggle": "site-task",
    "/periodic-tasks/interval": "site-task-interval",
    "/premium/toggle": "site-premium",
    "/legal-notices/send": "legal-notices-send",
    "/app-releases/{release_id}/delete": "app-release-delete",
}
# set apart: as a dict line the leak scan reads `password": "…"` as a password literal
COMMANDS["/users/{user_id}/password"] = "user-password"

_PANEL_SESSION = "the panel's own sign-in; a shell on the server needs none"
_OWN_PHONE = "pairs or signs in the signed-in admin's own phone; admin-reset-totp covers a lost one"

# panel POST route with no command on purpose -> why
WITHOUT_COMMAND = {
    "/login": _PANEL_SESSION,
    "/logout": _PANEL_SESSION,
    "/login/code": _PANEL_SESSION,
    "/enrol": "sets up the signed-in admin's authenticator; admin-reset-totp clears one from the shell",
    "/security/recovery-codes": "the signed-in admin's own recovery codes, shown once in the browser",
    "/devices/pair-code": _OWN_PHONE,
    "/devices/{device_id}/acknowledge": _OWN_PHONE,
    "/devices/{device_id}/remove": _OWN_PHONE,
    "/devices/pair": _OWN_PHONE,
    "/devices/challenge": _OWN_PHONE,
    "/devices/session": _OWN_PHONE,
    "/update": "the panel's one-click self-update; from the shell the server is updated with deploy-prod",
    "/app-releases": "the APK upload renar-frontend's build --publish makes with the API token",
    "/users/{user_id}/reset-login-limit": (
        "the sign-in limit lives only in the running server's memory, out of a command's reach; "
        "restarting the server clears it"
    ),
}


def _panel_post_routes() -> set[str]:
    """FastAPI keeps an included router as one nested entry in ``app.routes``;
    its effective contexts carry the prefixed paths."""
    routes = (
        ctx
        for route in app.routes
        for ctx in (route.effective_route_contexts() if hasattr(route, "effective_route_contexts") else [route])
    )
    return {
        route.path.removeprefix(_P)
        for route in routes
        if "POST" in (getattr(route, "methods", None) or ()) and route.path.startswith(f"{_P}/")
    }


def test_every_panel_action_has_a_command_or_a_reason():
    missing = sorted(_panel_post_routes() - COMMANDS.keys() - WITHOUT_COMMAND.keys())
    assert not missing, f"panel POST routes with no command and no reason: {missing}"


def test_the_lists_name_only_routes_that_exist_and_never_both():
    assert not COMMANDS.keys() & WITHOUT_COMMAND.keys()
    stale = sorted((COMMANDS.keys() | WITHOUT_COMMAND.keys()) - _panel_post_routes())
    assert not stale, f"no such panel POST route: {stale}"
    assert all(WITHOUT_COMMAND.values())


def test_every_mapped_command_is_installed():
    assert set(COMMANDS.values()) <= _SCRIPTS.keys()


def _admin_scripts() -> list[str]:
    return sorted(name for name, target in _SCRIPTS.items() if target.split(":")[0].split(".")[-1] in _ADMIN_MODULES)


@pytest.mark.parametrize("name", _admin_scripts())
def test_help_exits_0_through_the_entry_point(monkeypatch, capsys, name):
    module, attr = _SCRIPTS[name].split(":")
    monkeypatch.setattr(sys, "argv", [name, "--help"])
    with pytest.raises(SystemExit) as exc:
        getattr(importlib.import_module(module), attr)()
    assert exc.value.code == 0
    assert capsys.readouterr().out.startswith(f"usage: {name}")
