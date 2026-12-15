#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:33:23.491841
Revised: 2026/12/14 04:33:23.491841


Removing a comment removes its reply subtree, and every reply removed that
way is a decision of its own: its author gets the statement, and its reporters
the outcome (moderation/content_measures.py). "Parent removed" is the server's
reason, never a moderator's pick."""

import pytest
from _catalog_helpers import seed_title
from starlette.background import BackgroundTasks

from renar_backend.database import SessionLocal
from renar_backend.models import (
    Comment,
    CommentReport,
    MediaType,
    ModerationAction,
    ModerationDecision,
    ModerationDecisionReporter,
    ModerationReason,
)
from renar_backend.moderation import content_measures, decisions
from renar_backend.moderation.reasons import Ruling, parse_reason
from renar_backend.refusal import ActionRefused

pytestmark = pytest.mark.regression

SPAM = Ruling(moderator="admin", reason="spam", details="advert")


@pytest.fixture(autouse=True)
def _no_claims_from_other_tests():
    """Claims are process-local and keyed by decision id, which a fresh test
    database starts again: a send left queued by one test must not hold the id."""
    decisions._claims.clear()
    yield
    decisions._claims.clear()


def _thread(alice_id: int, bob_id: int, *, carol_id: int, dave_id: int) -> tuple[int, int, int]:
    """alice's comment; bob replies to it; dave replies to bob's reply; carol
    reported bob's reply. Returns (comment, bob's reply, dave's reply) ids."""
    with SessionLocal() as db:
        root = Comment(user_id=alice_id, title_id=seed_title(db, MediaType.tv_show, title="Dark"), text="parent")
        db.add(root)
        db.flush()
        reply = Comment(user_id=bob_id, parent_id=root.id, text="a reply by bob")
        db.add(reply)
        db.flush()
        nested = Comment(user_id=dave_id, parent_id=reply.id, text="a nested reply by dave")
        db.add(nested)
        db.flush()
        db.add(CommentReport(comment_id=reply.id, user_id=carol_id))
        db.commit()
        return root.id, reply.id, nested.id


def _decisions_by_user() -> dict[int, ModerationDecision]:
    with SessionLocal() as db:
        return {d.user_id: d for d in db.query(ModerationDecision)}


def _told_by(decision_id: int) -> list[int]:
    with SessionLocal() as db:
        return [t.reporter_id for t in db.query(ModerationDecisionReporter).filter_by(decision_id=decision_id)]


def test_each_removed_reply_gets_its_own_decision_and_its_reporters_are_told(alice, bob, make_user):
    carol, _ = make_user("carol")
    dave, _ = make_user("dave")
    root_id, reply_id, nested_id = _thread(alice[0]["id"], bob[0]["id"], carol_id=carol["id"], dave_id=dave["id"])
    tasks = BackgroundTasks()

    with SessionLocal() as db:
        removed_by = content_measures.delete_comment(db, db.get(Comment, root_id), SPAM, background_tasks=tasks)

    assert removed_by == alice[0]["id"]
    with SessionLocal() as db:
        assert [db.get(Comment, c) for c in (root_id, reply_id, nested_id)] == [None, None, None]
    by_user = _decisions_by_user()
    assert set(by_user) == {alice[0]["id"], bob[0]["id"], dave["id"]}
    assert by_user[alice[0]["id"]].reason is ModerationReason.spam
    for user_id in (bob[0]["id"], dave["id"]):
        assert by_user[user_id].reason is ModerationReason.parent_removed
        assert by_user[user_id].action is ModerationAction.comment_removed
    assert by_user[bob[0]["id"]].from_report is True
    assert _told_by(by_user[bob[0]["id"]].id) == [carol["id"]]
    assert len(tasks.tasks) == 3  # one statement per decision, each queued once


def test_a_moderator_cannot_pick_the_parent_removed_reason():
    with pytest.raises(ActionRefused) as refused:
        parse_reason(ModerationAction.comment_removed, ModerationReason.parent_removed.value)
    assert refused.value.status == 422
