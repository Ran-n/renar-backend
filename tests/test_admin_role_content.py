#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/19 22:51:49.738984
Revised: 2026/12/26 00:42:09.623083

What a moderator may do to the content of an account that holds a role
(routers/admin/_guard.py): nothing. Its comments, reviews, profile reports and
decisions are refused with 403 and shown without buttons, as its account page
is; an ordinary account's stay open, and an admin acts on everything.
"""

import pytest
from _admin_account_helpers import enrol, grant
from _catalog_helpers import catalog_title_id
from test_admin_roles import moderator  # noqa: F401 a fixture

from renar_backend.database import SessionLocal
from renar_backend.models import (
    AdminRole,
    Comment,
    CommentReport,
    MailStatus,
    ModerationAction,
    ModerationDecision,
    ModerationReason,
    Review,
    ReviewReport,
    User,
    UserReport,
)

ACTIONS = [
    "/comments/{comment}/delete",
    "/comments/{comment}/dismiss-reports",
    "/reported-reviews/{review}/delete",
    "/reported-reviews/{review}/dismiss",
    "/reported-users/{user}/dismiss",
    "/decisions/{decision}/resend",
]
PAGES = ["/comments", "/reported-reviews", "/reported-users", "/decisions"]


def _ruling(action: str) -> dict[str, str]:
    """The form a moderation action takes: a dismissal's reason is always "no breach"."""
    return {"reason": ModerationReason.no_breach if "dismiss" in action else ModerationReason.spam}


def _content_of(user_id: int, reporter_id: int) -> dict[str, int]:
    """A reported comment, review and profile and an unsent decision of ``user_id``."""
    title_id = catalog_title_id("film", 949, "Heat")
    with SessionLocal() as db:
        comment = Comment(user_id=user_id, title_id=title_id, text="a comment")
        review = Review(user_id=user_id, title_id=title_id, text="a review", rating=80)
        decision = ModerationDecision(
            action=ModerationAction.comment_removed,
            reason=ModerationReason.spam,
            moderator="root",
            user_id=user_id,
            username=db.get(User, user_id).username,
            email_status=MailStatus.failed,
        )
        db.add_all([comment, review, decision])
        db.flush()
        db.add_all([
            CommentReport(comment_id=comment.id, user_id=reporter_id),
            ReviewReport(review_id=review.id, reporter_id=reporter_id),
            UserReport(reported_user_id=user_id, reporter_id=reporter_id),
        ])
        db.commit()
        return {"comment": comment.id, "review": review.id, "user": user_id, "decision": decision.id}


@pytest.fixture
def reporter(make_user) -> int:
    return make_user("reporter")[0]["id"]


@pytest.fixture(params=[AdminRole.admin, AdminRole.moderator])
def boss_content(request, moderator, make_user, reporter) -> dict[str, int]:  # noqa: F811 the fixture above
    boss = make_user("boss")[0]["id"]
    grant("boss", request.param)
    return _content_of(boss, reporter)


@pytest.mark.parametrize("action", ACTIONS)
def test_a_moderator_cannot_act_on_a_role_holders_content(client, boss_content, action):
    r = client.post("/admin" + action.format(**boss_content), data=_ruling(action), follow_redirects=False)

    assert r.status_code == 403 and "Admins only" in r.text
    with SessionLocal() as db:
        assert db.get(Comment, boss_content["comment"]) and db.get(Review, boss_content["review"])
        assert db.query(CommentReport).count() == db.query(ReviewReport).count() == db.query(UserReport).count() == 1


@pytest.mark.parametrize("action", ACTIONS)
def test_a_moderator_still_acts_on_an_ordinary_accounts_content(client, moderator, reporter, action):  # noqa: F811 the imported fixture
    content = _content_of(moderator["id"], reporter)

    r = client.post("/admin" + action.format(**content), data=_ruling(action), follow_redirects=False)

    assert r.status_code == 303, r.text


@pytest.mark.parametrize("page", PAGES)
def test_a_moderator_sees_buttons_only_on_ordinary_accounts_content(
    client,
    boss_content,
    moderator,  # noqa: F811 the imported fixture
    reporter,
    page,
):
    plain = _content_of(moderator["id"], reporter)

    text = client.get("/admin" + page).text

    paths = [a for a in ACTIONS if a.startswith(page + "/")]
    assert paths
    for path in paths:
        assert f'action="/admin{path.format(**plain)}"' in text
        assert f'action="/admin{path.format(**boss_content)}"' not in text
    assert "boss" in text  # still listed, only its buttons are gone


@pytest.mark.parametrize("page", PAGES)
def test_an_admin_sees_the_buttons_on_a_moderators_content(client, ada, clock, make_user, reporter, page):
    other = make_user("mod")[0]["id"]
    grant("mod", AdminRole.moderator)
    content = _content_of(other, reporter)
    enrol(client, clock)

    text = client.get("/admin" + page).text

    for path in (a for a in ACTIONS if a.startswith(page + "/")):
        assert f'action="/admin{path.format(**content)}"' in text


def test_an_admin_deletes_a_moderators_comment(client, ada, clock, make_user, reporter):
    other = make_user("mod")[0]["id"]
    grant("mod", AdminRole.moderator)
    content = _content_of(other, reporter)
    enrol(client, clock)

    r = client.post(
        f"/admin/comments/{content['comment']}/delete", data={"reason": ModerationReason.spam}, follow_redirects=False
    )

    assert r.status_code == 303
    with SessionLocal() as db:
        assert db.get(Comment, content["comment"]) is None


@pytest.mark.parametrize("raw", ["%C2%B2", "x"])
def test_a_content_id_that_isnt_a_number_is_refused_not_a_crash(client, moderator, raw):  # noqa: F811 the imported fixture
    r = client.post(f"/admin/comments/{raw}/delete", data={"reason": ModerationReason.spam}, follow_redirects=False)
    assert r.status_code == 422


def test_content_that_is_gone_gets_the_routes_own_404(client, moderator):  # noqa: F811 the imported fixture
    r = client.post("/admin/comments/999999/delete", data={"reason": ModerationReason.spam}, follow_redirects=False)
    assert r.status_code == 404


def _thread(*authors: int) -> list[int]:
    """A comment and a chain of replies, each answering the one before; their ids."""
    title_id = catalog_title_id("film", 949, "Heat")
    ids: list[int] = []
    with SessionLocal() as db:
        for author in authors:
            place = {"parent_id": ids[-1]} if ids else {"title_id": title_id}
            comment = Comment(user_id=author, text="words", **place)
            db.add(comment)
            db.flush()
            ids.append(comment.id)
        db.commit()
    return ids


def _delete(client, comment_id: int) -> int:
    path = f"/admin/comments/{comment_id}/delete"
    return client.post(path, data={"reason": ModerationReason.spam}, follow_redirects=False).status_code


@pytest.mark.parametrize("role", [AdminRole.admin, AdminRole.moderator])
def test_a_moderator_cannot_delete_a_comment_a_role_holder_replied_beneath(
    client,
    moderator,  # noqa: F811 the imported fixture
    make_user,
    reporter,
    role,
):
    boss = make_user("boss")[0]["id"]
    grant("boss", role)
    root, reply, _boss_reply = _thread(moderator["id"], reporter, boss)

    assert (_delete(client, root), _delete(client, reply)) == (403, 403)

    with SessionLocal() as db:
        assert db.query(Comment).count() == 3
    text = client.get("/admin/comments").text
    assert f'action="/admin/comments/{root}/delete"' not in text
    assert f'action="/admin/comments/{reply}/delete"' not in text


def test_a_moderator_deletes_a_comment_over_their_own_and_ordinary_replies(client, moderator, reporter):  # noqa: F811 the imported fixture
    with SessionLocal() as db:
        mia = db.query(User).filter_by(username="mia").one().id
    root, *_replies = _thread(moderator["id"], reporter, mia)
    assert f'action="/admin/comments/{root}/delete"' in client.get("/admin/comments").text

    assert _delete(client, root) == 303

    with SessionLocal() as db:
        assert db.query(Comment).count() == 0


def test_an_admin_deletes_a_comment_a_moderator_replied_to(client, ada, clock, make_user, reporter):
    other = make_user("mod")[0]["id"]
    grant("mod", AdminRole.moderator)
    root, _reply = _thread(reporter, other)
    enrol(client, clock)
    assert f'action="/admin/comments/{root}/delete"' in client.get("/admin/comments").text
    assert _delete(client, root) == 303
