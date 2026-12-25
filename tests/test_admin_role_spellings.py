#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.404883
Revised: 2026/12/25 19:50:21.148848

A moderator can't act on an account with a role, or on its content, however the
id in the path is spelled: the role check (routers/admin/_guard.py) reads it
with the validator the route's own parameter goes through.
"""

import pytest
from _admin_account_helpers import grant
from test_admin_role_content import _content_of, _ruling
from test_admin_roles import moderator  # noqa: F401 a fixture

from renar_backend.models import AdminRole
from renar_backend.routers.admin._roles import MODERATOR_ROUTES

pytestmark = pytest.mark.regression

# Spellings the routes read as the same id, then ones they refuse (422).
SAME_ID = ["{}.0", "{}.000", " {}", "{} ", "%09{}", "+{}", "0{}", "{}.0%20", "0" * 5000 + "{}"]
NO_ID = ["{}e0", "{}.", "{}.5", "0x{}", "%EF%BC%90{}", "{},{}"]
PARAMETERS = {"{user_id}": "user", "{comment_id}": "comment", "{review_id}": "review", "{decision_id}": "decision"}
ACTIONS = sorted(path for method, path in MODERATOR_ROUTES if method == "POST" and any(p in path for p in PARAMETERS))


@pytest.fixture
def content(moderator, make_user) -> dict[str, int]:  # noqa: F811 the fixture above
    """What belongs to ``boss``, who has a role."""
    reporter, boss = make_user("reporter")[0]["id"], make_user("boss")[0]["id"]
    grant("boss", AdminRole.moderator)
    return _content_of(boss, reporter)


def _answers(client, action: str, content: dict[str, int], *, spellings: list[str]) -> dict[str, int]:
    parameter = next(name for name in PARAMETERS if name in action)
    row_id = str(content[PARAMETERS[parameter]])
    return {
        spelling[-20:]: client.post(
            "/admin" + action.replace(parameter, spelling.replace("{}", row_id)),
            data=_ruling(action),
            follow_redirects=False,
        ).status_code
        for spelling in spellings
    }


def test_the_protected_actions_are_all_here():
    assert len(ACTIONS) == 16


@pytest.mark.parametrize("action", ACTIONS)
def test_every_spelling_of_a_role_holders_id_is_refused(client, content, action):
    assert set(_answers(client, action, content, spellings=SAME_ID).values()) == {403}


@pytest.mark.parametrize("action", ACTIONS)
def test_what_the_route_cannot_read_as_an_id_reaches_nobody(client, content, action):
    assert set(_answers(client, action, content, spellings=NO_ID).values()) == {422}
