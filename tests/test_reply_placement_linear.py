#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:59:18.260521
Revised: 2026/12/14 23:29:58.748576

Regression tests for reply placement in the Renar and TV Time comment imports:
a reply that arrives before its parent is placed once its parent is, in one pass
over the replies, so a long reversed chain costs one step per reply (it used to
cost one full pass per level). The depth cap, the orphan count and the id map
keep their behaviour.
"""

import itertools
import time
from collections import Counter
from datetime import UTC, datetime

import pytest

from renar_backend.catalog.titles import TitleSpec, find_or_create_title
from renar_backend.constants import MAX_REPLY_DEPTH
from renar_backend.database import SessionLocal
from renar_backend.models import Comment, MediaType
from renar_backend.users import renar_import_comments, tvtime_import
from renar_backend.users.renar_import_run import ImportRun

pytestmark = pytest.mark.regression

CHAIN = 2000  # long enough that a pass per level would be quadratic, short enough to run in well under a second


def _chain_rows(count: int, root: str) -> list[dict]:
    """Replies c1..c<count>, each under the one before it (c1 under the root), in file order."""
    return [
        {
            "id": f"c{i}",
            "parent_id": root if i == 1 else f"c{i - 1}",
            "text": f"reply {i}",
            "created_at": "2020-01-01T10:00:00Z",
        }
        for i in range(1, count + 1)
    ]


def _root_comment(db, user_id: int) -> Comment:
    title = find_or_create_title(db, TitleSpec(MediaType.film, title="Thread film"))
    comment = Comment(user_id=user_id, title_id=title.id, text="the root", created_at=datetime.now(UTC))
    db.add(comment)
    db.commit()
    return comment


def _renar_job(db, user_id: int) -> renar_import_comments._CommentImport:
    run = ImportRun(
        user_id=user_id, summary={"comments": 0, "comments_skipped": 0}, report=lambda **f: None, rewatches_left=0
    )
    return renar_import_comments._CommentImport(db, run)


def test_a_reversed_renar_reply_chain_places_in_order_and_cuts_at_the_depth_cap(alice):
    user, _ = alice
    with SessionLocal() as db:
        root = _root_comment(db, user["id"])
        job = _renar_job(db, user["id"])
        job.keep({"id": "r"}, root.id, 0)
        pending = list(reversed(_chain_rows(CHAIN, "r")))
        started = time.perf_counter()
        orphans = job.replies(pending)
        elapsed = time.perf_counter() - started
        placed = db.query(Comment).filter(Comment.parent_id.isnot(None)).order_by(Comment.id).all()
    assert orphans == []
    assert job.done == CHAIN  # one step per reply: a pass per level would visit the chain again and again
    assert elapsed < 5, f"{CHAIN} reversed replies took {elapsed:.2f}s"
    assert len(placed) == MAX_REPLY_DEPTH - 1  # replies up to the cap are kept, the rest are cut
    assert [c.text for c in placed] == [f"reply {i}" for i in range(1, MAX_REPLY_DEPTH)]
    assert job.dropped == Counter({"replies nested deeper than a thread shows": CHAIN - (MAX_REPLY_DEPTH - 1)})


def test_renar_replies_whose_parent_is_outside_the_export_are_returned_as_orphans(alice):
    user, _ = alice
    with SessionLocal() as db:
        root = _root_comment(db, user["id"])
        job = _renar_job(db, user["id"])
        job.keep({"id": "r"}, root.id, 0)
        rows = [{"id": "a", "parent_id": "elsewhere", "text": "orphan"}, {"id": "b", "parent_id": "a", "text": "child"}]
        orphans = job.replies(rows)
    assert [row["id"] for row in orphans] == ["a", "b"]


def test_renar_replies_to_a_dropped_comment_are_dropped_with_it(alice):
    user, _ = alice
    with SessionLocal() as db:
        root = _root_comment(db, user["id"])
        job = _renar_job(db, user["id"])
        job.keep({"id": "r"}, root.id, 0)
        job.skip_content({"id": "gone"}, "dropped for its content")
        rows = [{"id": "x", "parent_id": "gone", "text": "reply to a dropped one"}]
        assert job.replies(rows) == []
    assert job.dropped["replies to a comment that was skipped"] == 1


def _tvtime_replies(monkeypatch):
    """The TV Time import's reply state, with the database write for a reply stubbed out."""
    stub = tvtime_import._Import.__new__(tvtime_import._Import)
    stub.summary = {"comments": 0, "comments_skipped": 0}
    stub.user_id = 0
    stub._comment_depth = {}
    stub._cut_replies = set()
    stub._dropped_replies = Counter()
    ids = itertools.count(101)
    monkeypatch.setattr(stub, "_create_reply", lambda parent, text, created_at: (next(ids), True), raising=False)
    return stub


def test_a_reversed_tvtime_reply_chain_places_in_order_and_cuts_at_the_depth_cap(monkeypatch):
    stub = _tvtime_replies(monkeypatch)
    created_at = datetime.now(UTC)
    pending = [(f"c{i}", "r" if i == 1 else f"c{i - 1}", f"reply {i}", created_at) for i in range(1, CHAIN + 1)]
    mapping = {"r": 1}
    stub._comment_depth[1] = 0
    settled = []
    real_settle = stub._settle_reply
    monkeypatch.setattr(stub, "_settle_reply", lambda row, mapping: (settled.append(row), real_settle(row, mapping)))
    started = time.perf_counter()
    stub._resolve_pending_replies(list(reversed(pending)), mapping)
    elapsed = time.perf_counter() - started
    assert len(settled) == CHAIN  # one step per reply: a pass per level would settle the chain again and again
    assert elapsed < 5, f"{CHAIN} reversed replies took {elapsed:.2f}s"
    assert stub.summary["comments"] == MAX_REPLY_DEPTH - 1
    assert stub.summary["comments_skipped"] == CHAIN - (MAX_REPLY_DEPTH - 1)
    assert len(mapping) == MAX_REPLY_DEPTH  # the root plus the replies placed under it
    assert stub._dropped_replies[tvtime_import._TOO_DEEP] == CHAIN - (MAX_REPLY_DEPTH - 1)


def test_tvtime_replies_to_a_missing_parent_are_counted_as_skipped(monkeypatch):
    stub = _tvtime_replies(monkeypatch)
    created_at = datetime.now(UTC)
    pending = [("a", "nowhere", "orphan", created_at), ("b", "a", "child", created_at)]
    stub._resolve_pending_replies(pending, {"r": 1})
    assert stub.summary["comments_skipped"] == 2
    assert stub.summary["comments"] == 0
