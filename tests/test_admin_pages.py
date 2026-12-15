#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:08.231326
Revised: 2026/12/14 00:31:50.345780

Admin pages as a browser gets them: confirmations that hold for any
username, links to the page that has the needed form, names for every
control, the shared table script and reported comments first.
"""

import html
import json
import re
from datetime import timedelta
from html.parser import HTMLParser

import pytest
from _query_count import recorded_queries
from _race_helpers import commit_elsewhere

from renar_backend.database import SessionLocal
from renar_backend.models import Comment, CommentReport, EndpointStat, User, utcnow
from renar_backend.routers.admin import _html, moderation

EVIL = "');alert(1)//\"<b>"
PAGES = [
    "/users",
    "/comments",
    "/reported-reviews",
    "/reported-users",
    "/decisions",
    "/bans",
    "/settings",
    "/invites",
    "/periodic-tasks",
    "/premium",
    "/app-releases",
    "/usage",
]


class _Controls(HTMLParser):
    """Collects each form control with its accessible-name sources."""

    def __init__(self):
        super().__init__()
        self.handlers: list[str] = []
        self.unnamed: list[dict] = []
        self.controls: list[dict] = []
        self.label_for: set[str] = set()
        self._labels = 0

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "onsubmit" in a:
            self.handlers.append(a["onsubmit"])
        if tag == "label":
            self._labels += 1
            self.label_for.add(a.get("for", ""))
        if tag in {"input", "select", "textarea"} and a.get("type") not in {"hidden", "submit"}:
            self.controls.append({**a, "wrapped": self._labels > 0 and a.get("type") != "checkbox"})

    def handle_endtag(self, tag):
        self._labels -= tag == "label"

    def nameless(self) -> list[dict]:
        return [c for c in self.controls if not (c["wrapped"] or c.get("aria-label") or c.get("id") in self.label_for)]


def _parse(text: str) -> _Controls:
    parser = _Controls()
    parser.feed(text)
    return parser


def _user(user_id: int) -> User:
    with SessionLocal() as db:
        return db.get(User, user_id)


# ---------- confirmations ----------


@pytest.mark.parametrize("name", [EVIL, "O'Brien", "back\\slash", "</script>", "a\nb"])
def test_confirm_attr_survives_any_text(name):
    attr = _html.confirm_attr(f"Delete [{name}]?")
    value = html.unescape(attr.removeprefix('onsubmit="').removesuffix('"'))

    assert attr.count('"') == 2  # nothing closes the attribute early
    call = re.fullmatch(r"return confirm\((.*)\)", value, re.DOTALL)
    assert json.loads(call.group(1)) == f"Delete [{name}]?"  # one JS string, nothing after it


@pytest.mark.parametrize("state", ["plain", "premium", "verified", "requested"])
def test_a_hostile_username_never_leaves_the_confirm_string(client, admin_enabled, alice, state):
    user, headers = alice
    client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "hi"}, headers=headers)
    with SessionLocal() as db:
        row = db.get(User, user["id"])
        row.username = EVIL
        row.premium_until = utcnow() + timedelta(days=3) if state == "premium" else None
        row.verified = state == "verified"
        row.verification_requested = state == "requested"
        db.commit()

    for path in (f"/users/{user['id']}", "/users", "/comments"):
        page = client.get(f"/admin{path}", headers=admin_enabled).text
        for handler in _parse(page).handlers:
            inside = re.fullmatch(r"return confirm\((.*)\)", handler, re.DOTALL)
            assert isinstance(json.loads(inside.group(1)), str)
        assert "<b>" not in page


def test_avatar_placeholder_is_the_first_character_not_its_escape():
    assert _html.avatar_letter("<script>") == "&lt;"
    assert _html.avatar_letter("alice") == "A"


# ---------- forms that work ----------


def test_user_list_links_to_the_page_where_a_reason_is_picked(client, admin_enabled, alice):
    user, _ = alice
    page = client.get("/admin/users", headers=admin_enabled).text

    assert f'/users/{user["id"]}/ban"' not in page and f'/users/{user["id"]}/delete"' not in page
    assert page.count(f'href="/admin/users/{user["id"]}#actions"') == 2
    detail = client.get(f"/admin/users/{user['id']}", headers=admin_enabled).text
    assert 'id="actions"' in detail and f'/users/{user["id"]}/ban"' in detail


@pytest.mark.parametrize("path", PAGES)
def test_every_control_has_an_accessible_name(client, admin_enabled, alice, path):
    _, headers = alice
    client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "hi"}, headers=headers)
    client.post("/admin/invites/create", headers=admin_enabled)

    page = client.get(f"/admin{path}", headers=admin_enabled)

    assert page.status_code == 200
    assert _parse(page.text).nameless() == []


def test_user_page_controls_have_accessible_names(client, admin_enabled, alice):
    page = client.get(f"/admin/users/{alice[0]['id']}", headers=admin_enabled).text
    assert _parse(page).nameless() == []


# ---------- tables ----------


def test_user_dates_sort_by_time_not_by_day_of_month(client, admin_enabled, alice):
    joined = _user(alice[0]["id"]).created_at.isoformat()
    commit_elsewhere(User(username="never", email="never@example.com", password_hash="x"))
    page = client.get("/admin/users", headers=admin_enabled).text
    assert f'data-sort="{joined}"' in page
    assert 'data-sort=""' in page  # never signed in


@pytest.mark.parametrize("path", ["/users", "/invites"])
def test_refresh_binds_once_and_follows_an_expired_session(client, admin_enabled, path):
    page = client.get(f"/admin{path}", headers=admin_enabled).text
    script = page.split("<script>", 1)[1]
    assert script.count("bindSort(document.getElementById(") == 1
    assert "res.redirected" in script
    assert 'id="refresh-error" role="alert"' in page
    assert "console.error" not in script


# ---------- comments ----------


def test_a_reported_comment_shows_before_newer_ones(client, admin_enabled, alice, bob, monkeypatch):
    monkeypatch.setattr(moderation, "_PAGE_LIMIT", 1)
    _, headers = alice
    for text in ("old and reported", "new and fine"):
        client.post("/comments", json={"media_type": "film", "title": "Heat", "text": text}, headers=headers)
    with SessionLocal() as db:
        old = db.query(Comment).filter(Comment.text == "old and reported").one()
        db.add(CommentReport(comment_id=old.id, user_id=bob[0]["id"], reason="rude <b>words</b>"))
        db.commit()

    page = client.get("/admin/comments", headers=admin_enabled).text

    assert "old and reported" in page and "new and fine" not in page
    assert "rude &lt;b&gt;words&lt;/b&gt;" in page
    assert "showing 1, reported ones first" in page


def test_comment_targets_cost_the_same_queries_for_any_number(client, admin_enabled, alice):
    user, headers = alice
    root = client.post(
        "/comments", json={"media_type": "film", "title": "Heat", "text": "root"}, headers=headers
    ).json()["id"]
    with SessionLocal() as db:
        db.add_all([Comment(user_id=user["id"], parent_id=root, text=f"reply {i}") for i in range(8)])
        db.commit()
        comments = db.query(Comment).all()
        with recorded_queries() as statements:
            targets = moderation._comment_targets(db, comments)

    assert len(statements) == 3  # which comments still exist, their scopes, their titles: however many there are
    assert all("Heat" in cell for cell in targets.values()) and len(targets) == 9


def test_comment_of_a_removed_title_still_renders(client):
    cell = moderation._target_cell(Comment(text="x"), None, (1, None, None))
    assert "(deleted title)" in cell


def test_usage_says_how_many_endpoints_the_list_leaves_out(client, admin_enabled):
    commit_elsewhere(*(EndpointStat(method="GET", path=f"/p{i}", user_id=None, count=2) for i in range(30)))
    page = client.get("/admin/usage", headers=admin_enabled).text
    assert re.search(r"\d+ requests across 30 endpoints, the busiest 25 shown", page)


# ---------- invite expiry ----------


def test_invite_expiry_comes_from_the_browser_clock(client, admin_enabled):
    """The server's UTC digits in a datetime-local input are read as local
    time: the default preset must be applied by the script instead, and an
    empty Custom must not mean "never"."""
    client.post("/admin/invites/create", headers=admin_enabled)
    page = client.get("/admin/invites", headers=admin_enabled).text
    assert not re.search(r'type="datetime-local"[^>]*value=', page)
    assert "group.querySelector('.chip.active').click();" in page
    assert "input.required = true;" in page


def test_the_periodic_tasks_page_has_each_group_once(client, admin_enabled):
    from renar_backend import task_runs

    page = client.get("/admin/periodic-tasks", headers=admin_enabled).text
    titles = re.findall(r'<div class="task-section-title">([^<]*)</div>', page)
    assert sorted(titles) == sorted({spec.group for spec in task_runs.TASKS})
