#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 14:25:45.656080
Revised: 2026/12/24 11:36:01.289334

The live test server's own `_itest/*` shortcuts (_test_server.py). Both this
repo's integration suite and renar-frontend's lean on them for state no real
API can reach yet (email confirmation, premium, reviewer whitelist, seeded
notifications, next-episode data, episode catalogs, an authenticator and its codes, a role),
so a shortcut that silently stopped working would make every downstream test
that uses it lie. Each one is checked for its visible effect through the real
API, plus its
unknown-target answer (`{"ok": false}`, never a 500).

`/_itest/drop_schema` is exercised by the `live_server` fixture's teardown.
"""

import uuid

import pytest

from .conftest import TEST_PASSWORD, register_and_login

pytestmark = pytest.mark.integration

_MISSING_USER = "itest_no_such_user"


def _new_user(http_client, live_server) -> tuple[str, dict]:
    username = f"itest_{uuid.uuid4().hex[:10]}"
    return username, register_and_login(http_client, live_server, username)


def test_confirm_email_unknown_user(http_client):
    r = http_client.post(f"/_itest/confirm_email/{_MISSING_USER}")
    assert r.status_code == 200
    assert r.json() == {"ok": False}


def test_set_premium_makes_user_premium(http_client, live_server):
    username, headers = _new_user(http_client, live_server)
    assert http_client.get("/auth/me", headers=headers).json()["is_premium"] is False
    r = http_client.post(f"/_itest/set_premium/{username}", params={"days": 3})
    assert r.json() == {"ok": True}
    assert http_client.get("/auth/me", headers=headers).json()["is_premium"] is True


def test_make_tester_gives_the_mark_and_premium_for_life(http_client, live_server):
    username, headers = _new_user(http_client, live_server)
    assert http_client.post(f"/_itest/make_tester/{username}").json() == {"ok": True}
    me = http_client.get("/auth/me", headers=headers).json()
    assert (me["is_tester"], me["premium_until"][:4]) == (True, "9999")


def test_make_tester_unknown_user(http_client):
    assert http_client.post(f"/_itest/make_tester/{_MISSING_USER}").json() == {"ok": False}


def test_set_premium_unknown_user(http_client):
    assert http_client.post(f"/_itest/set_premium/{_MISSING_USER}").json() == {"ok": False}


def test_whitelist_reviewer_is_idempotent(http_client, live_server):
    username, headers = _new_user(http_client, live_server)
    assert http_client.get("/auth/me", headers=headers).json()["is_reviewer"] is False
    for _ in range(2):  # second call takes the already-whitelisted path
        assert http_client.post(f"/_itest/whitelist_reviewer/{username}").json() == {"ok": True}
    assert http_client.get("/auth/me", headers=headers).json()["is_reviewer"] is True


def test_whitelist_reviewer_unknown_user(http_client):
    assert http_client.post(f"/_itest/whitelist_reviewer/{_MISSING_USER}").json() == {"ok": False}


def test_seed_notification_shows_up(http_client, live_server):
    username, headers = _new_user(http_client, live_server)
    r = http_client.post(f"/_itest/seed_notification/{username}", params={"title": "Seeded", "body": "Hello"})
    body = r.json()
    assert body["ok"] is True
    notifications = http_client.get("/notifications", headers=headers).json()
    assert [(n["id"], n["title"], n["body"]) for n in notifications] == [(body["id"], "Seeded", "Hello")]


def test_seed_notification_unknown_user(http_client):
    assert http_client.post(f"/_itest/seed_notification/{_MISSING_USER}").json() == {"ok": False}


def test_set_next_episode_feeds_upcoming(http_client, live_server):
    _, headers = _new_user(http_client, live_server)
    show = http_client.post(
        "/media",
        json={"title": "Itest Show", "media_type": "tv_show", "status": "watching"},
        headers=headers,
    ).json()
    r = http_client.post(
        f"/_itest/set_next_episode/{show['id']}",
        params={"days_until": 2, "season": 3, "episode": 4, "tmdb_id": 900124},
    )
    assert r.json() == {"ok": True}
    # the same shortcut without a TMDB link keeps the one the show has
    again = http_client.post(
        f"/_itest/set_next_episode/{show['id']}", params={"days_until": 2, "season": 3, "episode": 4}
    )
    assert again.json() == {"ok": True}
    upcoming = http_client.get("/upcoming", headers=headers).json()
    assert [(u["item_id"], u["days_until"], u["season"], u["episode"]) for u in upcoming] == [(show["id"], 2, 3, 4)]


def test_set_next_episode_unknown_item(http_client):
    r = http_client.post("/_itest/set_next_episode/2147483647", params={"days_until": 1})
    assert r.json() == {"ok": False}


def test_set_episodes_gives_a_show_its_next_episode_and_totals(http_client, live_server):
    _, headers = _new_user(http_client, live_server)
    show = http_client.post(
        "/media", json={"title": "Itest Seasons", "media_type": "tv_show", "status": "watching"}, headers=headers
    ).json()
    assert http_client.post(f"/_itest/set_episodes/{show['id']}", json=[2, 5]).json() == {"ok": True}
    watched = {"current_season": 2, "current_episode": 1}
    assert http_client.patch(f"/media/{show['id']}", json=watched, headers=headers).status_code == 200
    item = http_client.get(f"/media/{show['id']}", headers=headers).json()
    assert (item["next_season"], item["next_episode"], item["next_season_total_episodes"]) == (2, 2, 5)
    assert (item["total_seasons"], item["total_episodes"]) == (2, 7)


def test_set_episodes_unknown_item(http_client):
    assert http_client.post("/_itest/set_episodes/2147483647", json=[1]).json() == {"ok": False}


def _password_step(http_client, username: str):
    return http_client.post("/auth/login", data={"username": username, "password": TEST_PASSWORD})


def _code_step(http_client, username: str, code: str):
    challenge = _password_step(http_client, username).json()["challenge"]
    return http_client.post("/auth/login/code", json={"challenge": challenge, "code": code})


def test_a_seeded_authenticator_asks_for_its_code_and_the_step_lock_resets(http_client, live_server):
    username, _ = _new_user(http_client, live_server)
    seeded = http_client.post(f"/_itest/seed_authenticator/{username}").json()
    assert seeded["ok"] and seeded["secret"] and len(seeded["recovery_codes"]) == 10
    assert _password_step(http_client, username).json()["detail"] == "code_required"
    code = http_client.get(f"/_itest/authenticator_code/{username}").json()["code"]  # one code for every attempt

    assert _code_step(http_client, username, code).status_code == 200
    assert _code_step(http_client, username, code).status_code == 401  # its step is used up
    assert http_client.post(f"/_itest/reset_authenticator_step/{username}").json() == {"ok": True}
    assert _code_step(http_client, username, code).status_code == 200


def test_a_granted_role_makes_the_app_ask_for_a_set_up(http_client, live_server):
    username, _ = _new_user(http_client, live_server)
    assert http_client.post(f"/_itest/grant_role/{username}", params={"role": "moderator"}).json() == {"ok": True}
    r = _password_step(http_client, username)
    assert (r.status_code, r.json()["detail"]) == (403, "authenticator_required")
    assert http_client.get(f"/_itest/authenticator_code/{username}").json() == {"ok": False}  # nothing begun yet

    enrol = {"Authorization": f"Bearer {r.json()['challenge']}"}
    assert http_client.post("/auth/authenticator/begin", headers=enrol).status_code == 200
    code = http_client.get(f"/_itest/authenticator_code/{username}").json()["code"]  # from the pending secret
    confirmed = http_client.post("/auth/authenticator/confirm", json={"code": code}, headers=enrol)
    assert confirmed.status_code == 200 and confirmed.json()["access_token"]


def test_authenticator_shortcuts_for_an_unknown_or_bare_account(http_client, live_server):
    username, _ = _new_user(http_client, live_server)  # no authenticator
    assert http_client.get(f"/_itest/authenticator_code/{username}").json() == {"ok": False}
    assert http_client.post(f"/_itest/reset_authenticator_step/{username}").json() == {"ok": False}
    for method, path in (
        ("post", "seed_authenticator"),
        ("get", "authenticator_code"),
        ("post", "reset_authenticator_step"),
        ("post", "grant_role"),
    ):
        assert getattr(http_client, method)(f"/_itest/{path}/{_MISSING_USER}").json() == {"ok": False}
