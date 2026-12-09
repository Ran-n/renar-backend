#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.236748
Revised: 2026/12/09 10:41:10.514436

What each admin role may open in the panel.

``admin`` opens everything. ``moderator`` opens only what this table lists:
the moderation, reports, decisions and user pages, minus resetting a
password, changing the username or e-mail, granting or taking premium and
hard-deleting an account, and minus every action on an account that itself
has a role (checked in routers/admin/_guard.py).
A route missing from the table is admins only, so a new page is never open
to moderators by accident; ``tests/test_admin_roles.py`` walks every route
against its own copy of the rule.

Paths are route templates without the ``ADMIN_PATH`` prefix.
"""

import re

from ...models import AdminRole

# Reachable before or around a full session, whatever the role.
SIGN_IN_ROUTES: frozenset[tuple[str, str]] = frozenset({
    ("GET", "/login"),
    ("POST", "/login"),
    ("GET", "/login/code"),
    ("POST", "/login/code"),
    ("POST", "/logout"),
    ("GET", "/enrol"),
    ("POST", "/enrol"),
    # a paired phone signing in (JSON; answered by its own key, not a session)
    ("POST", "/devices/pair"),
    ("POST", "/devices/challenge"),
    ("POST", "/devices/session"),
})

MODERATOR_ROUTES: frozenset[tuple[str, str]] = frozenset({
    ("GET", ""),
    ("GET", "/"),
    ("GET", "/security"),
    ("POST", "/security/recovery-codes"),
    ("GET", "/devices"),
    ("POST", "/devices/pair-code"),
    ("POST", "/devices/{device_id}/remove"),
    ("POST", "/devices/{device_id}/acknowledge"),
    # moderation
    ("GET", "/comments"),
    ("POST", "/comments/{comment_id}/delete"),
    ("POST", "/comments/{comment_id}/dismiss-reports"),
    # reports
    ("GET", "/reported-reviews"),
    ("POST", "/reported-reviews/{review_id}/delete"),
    ("POST", "/reported-reviews/{review_id}/dismiss"),
    ("GET", "/reported-users"),
    ("POST", "/reported-users/{user_id}/dismiss"),
    # decisions
    ("GET", "/decisions"),
    ("POST", "/decisions/{decision_id}/resend"),
    # users: reading, and the moderation actions on an account
    ("GET", "/users"),
    ("GET", "/users/{user_id}"),
    ("GET", "/users/{user_id}/endpoints"),
    ("GET", "/users/{user_id}/library"),
    ("POST", "/users/{user_id}/ban"),
    ("POST", "/users/{user_id}/unban"),
    ("POST", "/users/{user_id}/whitelist-review"),
    ("POST", "/users/{user_id}/unwhitelist-review"),
    ("POST", "/users/{user_id}/reset-login-limit"),
    ("POST", "/users/{user_id}/reset-onboarding"),
    ("POST", "/users/{user_id}/cancel-deletion"),
    ("POST", "/users/{user_id}/verify"),
    ("POST", "/users/{user_id}/unverify"),
    ("POST", "/users/{user_id}/verify/deny"),
})

# Dashboard tiles and links a moderator sees (paths without the prefix).
MODERATOR_PAGES: frozenset[str] = frozenset({
    "/comments",
    "/reported-reviews",
    "/reported-users",
    "/decisions",
    "/users",
    "/security",
    "/devices",
})


def may_open(role: str, method: str, path: str) -> bool:
    """Whether ``role`` may send ``method`` to the route template ``path``."""
    if role == AdminRole.admin:
        return True
    return role == AdminRole.moderator and (method, path) in MODERATOR_ROUTES


def may_see(role: str, page: str) -> bool:
    """Whether ``role``'s dashboard and navigation show a link to ``page``."""
    return role == AdminRole.admin or (role == AdminRole.moderator and page in MODERATOR_PAGES)


class AdminForbidden(Exception):
    """A signed-in admin opened a page or action their role doesn't allow;
    main.py answers it with a 403 "admins only" page."""

    def __init__(self, username: str, method: str, path: str, *, needs_password: bool = False):
        super().__init__(f"{username} may not {method} {path}")
        # a phone's session asked for what needs a password + code sign-in
        self.needs_password = needs_password


def _template_pattern(template: str) -> re.Pattern[str]:
    """``/users/{user_id}/ban`` as a pattern matching ``/users/12/ban``."""
    parts = ("[^/]+" if part.startswith("{") else re.escape(part) for part in template.split("/"))
    return re.compile("/".join(parts))


def _form_allowed(role: str, action: str) -> bool:
    """Whether ``role`` may POST to the concrete admin path ``action``."""
    if role == AdminRole.admin:
        return True
    return role == AdminRole.moderator and any(
        method == "POST" and _template_pattern(template).fullmatch(action) for method, template in MODERATOR_ROUTES
    )


def hide_forbidden_forms(page: str, role: str, prefix: str, *, target_holds_role: bool = False) -> str:
    """``page`` without the forms that post where ``role`` may not, so a
    moderator isn't shown buttons that would only answer 403. On the page of
    an account that holds a role, a moderator may do nothing at all."""
    if role == AdminRole.admin:
        return page

    def keep(match: re.Match[str]) -> str:
        return match.group(0) if not target_holds_role and _form_allowed(role, match.group(1)) else ""

    form = re.compile(rf'<form\b[^>]*\baction="{re.escape(prefix)}([^"?]*)[^"]*"[^>]*>.*?</form>', re.S)
    return form.sub(keep, page)
