#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:43.850003
Revised: 2026/12/23 14:19:50.263789

Lists through a Renar import (users/renar_import_lists.py): which list a row goes
into, what is left out and counted, and the cap an ordinary add obeys.
"""

from datetime import UTC, datetime

import pytest
from _race_helpers import commit_elsewhere
from _renar_archive import archive, film, run_import

from renar_backend.database import SessionLocal
from renar_backend.models import List, ReviewWhitelist, Title
from renar_backend.users import renar_import_lists, renar_import_titles

pytestmark = pytest.mark.regression


def _lists(user_id: int) -> list[tuple[str, list[str]]]:
    with SessionLocal() as db:
        lists = db.query(List).filter(List.user_id == user_id).order_by(List.id)
        return [(lst.name, [i.title_ref.title for i in sorted(lst.items, key=lambda i: i.position)]) for lst in lists]


def _row(name: object, *titles: str, **fields) -> dict:
    return {"name": name, "items": [film(title) for title in titles], **fields}


def test_a_list_of_the_same_name_gains_what_it_lacks_after_its_own(alice):
    user_id = alice[0]["id"]
    run_import(user_id, archive(lists=[_row("Best", "Heat", "Ran")]))
    summary = run_import(user_id, archive(lists=[_row("Best", "Up", "Ran", "Up")]))
    assert _lists(user_id) == [("Best", ["Heat", "Ran", "Up"])]
    assert (summary["lists"], summary["list_items"], summary["list_items_skipped"]) == (0, 1, 0)


def test_two_lists_with_one_name_stay_two_and_go_back_into_themselves(alice):
    user_id = alice[0]["id"]
    rows = [
        _row("Best", "Heat", created_at="2026-08-01T00:00:00+00:00"),
        _row("Best", "Ran", created_at="2026-09-01T00:00:00+00:00"),
    ]
    run_import(user_id, archive(lists=rows))
    assert _lists(user_id) == [("Best", ["Heat"]), ("Best", ["Ran"])]
    run_import(user_id, archive(lists=rows[::-1]))
    assert _lists(user_id) == [("Best", ["Heat"]), ("Best", ["Ran"])]


def test_unusable_lists_and_items_are_counted(alice):
    user_id = alice[0]["id"]
    rows = [_row(" ", "Heat"), 7, {"name": "Odd", "items": [film(""), {"source": "songs", "title": "x"}, film("Up")]}]
    summary = run_import(user_id, archive(lists=rows))
    assert _lists(user_id) == [("Odd", ["Up"])]
    assert (summary["lists_skipped"], summary["list_items_skipped"]) == (2, 2)


def test_a_date_still_to_come_is_not_kept(alice):
    run_import(alice[0]["id"], archive(lists=[_row("Best", created_at="2999-01-01T00:00:00+00:00")]))
    with SessionLocal() as db:
        assert db.query(List).one().created_at <= datetime.now(UTC)


def test_a_list_is_never_filled_past_the_cap(alice, monkeypatch):
    monkeypatch.setattr(renar_import_lists, "MAX_ITEMS_PER_LIST", 2)
    user_id = alice[0]["id"]
    summary = run_import(user_id, archive(lists=[_row("Best", "Heat", "Ran", "Up")]))
    assert (summary["list_items"], summary["list_items_skipped"]) == (2, 1)
    summary = run_import(user_id, archive(lists=[_row("Best", "Up")]))
    assert (summary["list_items"], summary["list_items_skipped"]) == (0, 1)
    assert _lists(user_id) == [("Best", ["Heat", "Ran"])]


def test_a_title_the_cleanup_takes_meanwhile_loses_only_its_item(alice, monkeypatch):
    real = renar_import_lists.lock_list_for_add

    def cleaned_first(db, lst):
        with SessionLocal() as other:
            other.query(Title).filter(Title.title == "Heat").delete()
            other.commit()
        return real(db, lst)

    monkeypatch.setattr(renar_import_lists, "lock_list_for_add", cleaned_first)
    summary = run_import(alice[0]["id"], archive(lists=[_row("Best", "Heat", "Ran")]))
    assert _lists(alice[0]["id"]) == [("Best", ["Ran"])]
    assert (summary["list_items"], summary["list_items_skipped"]) == (1, 1)


def test_a_comment_or_review_whose_title_is_gone_is_left_out(alice, monkeypatch):
    user_id = alice[0]["id"]
    commit_elsewhere(ReviewWhitelist(user_id=user_id))
    monkeypatch.setattr(renar_import_titles, "lock_for_reference", lambda _db, _title: None)
    reviews = [film("Heat", text="Grand", rating=90)]
    comments = [film("Heat", id=1, parent_id=None, text="nice")]
    summary = run_import(user_id, archive(reviews=reviews, comments=comments))
    assert (summary["reviews_skipped"], summary["comments_skipped"]) == (1, 1)
    assert (summary["reviews"], summary["comments"]) == (0, 0)


def test_a_list_deleted_during_the_import_loses_only_its_items(alice, monkeypatch):
    user_id = alice[0]["id"]
    commit_elsewhere(List(user_id=user_id, name="Best"))
    real = renar_import_lists.lock_list_for_add

    def deleted_first(db, lst):
        if lst.name == "Best":
            with SessionLocal() as other:
                other.query(List).filter(List.id == lst.id).delete()
                other.commit()
        return real(db, lst)

    monkeypatch.setattr(renar_import_lists, "lock_list_for_add", deleted_first)
    summary = run_import(user_id, archive(lists=[_row("Best", "Heat"), _row("Next", "Ran")]))
    assert _lists(user_id) == [("Next", ["Ran"])]
    assert (summary["list_items"], summary["list_items_skipped"]) == (1, 1)
