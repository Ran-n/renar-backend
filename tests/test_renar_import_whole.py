#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:44.504785
Revised: 2026/12/23 13:25:44.504785

Moving house with a Renar export: what alice made (reviews, lists, links, dates,
blocks, pictures) is exported, imported into bob's empty account and read back
the same; importing it a second time adds nothing.
"""

import json
from datetime import UTC, datetime, timedelta

import pytest
from _media_helpers import _create, _png_b64, _set_premium
from _race_helpers import commit_elsewhere
from _renar_archive import run_import
from sqlalchemy import update

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, List, Review, ReviewWhitelist, User, UserBlock
from renar_backend.users import export, export_data, export_library

pytestmark = pytest.mark.regression

_LONG_AGO = datetime(2026, 8, 1, 9, 30, tzinfo=UTC)


def _date_everything_long_ago(user_id: int) -> None:
    """Move what alice made into the past, so a date that didn't travel shows."""
    dates = {"created_at": _LONG_AGO, "updated_at": _LONG_AGO + timedelta(days=1)}
    with SessionLocal() as db:
        for model in (LibraryEntry, List, Review):
            db.execute(update(model).where(model.user_id == user_id).values(**dates))
        db.execute(update(UserBlock).where(UserBlock.blocker_id == user_id).values(created_at=_LONG_AGO))
        db.commit()


def _fill_account(client, headers, *, blocked_id: int) -> None:
    show = _create(client, headers, media_type="tv_show", title="Dark", url="https://example.org/dark")
    film = _create(client, headers, title="Heat")
    client.put(f"/media/{show['id']}/episodes/1/2/still", json={"image_b64": _png_b64((1, 2, 3))}, headers=headers)
    client.put(f"/media/{film['id']}/poster", json={"image_b64": _png_b64((9, 9, 9))}, headers=headers)
    client.put(f"/media/{film['id']}/backdrop", json={"image_b64": _png_b64((8, 8, 8))}, headers=headers)
    images = {"avatar_b64": _png_b64((7, 7, 7)), "background_b64": _png_b64((6, 6, 6))}
    client.patch("/auth/profile", json=images, headers=headers).raise_for_status()
    where = {"media_type": "film", "title": "Heat"}
    client.post(
        "/media/reviews", params=where, json={"text": "Grand", "rating": 91}, headers=headers
    ).raise_for_status()
    lst = client.post("/lists", json={"name": "Best"}, headers=headers).json()
    for title in ({"media_type": "film", "title": "Heat"}, {"media_type": "tv_show", "title": "Dark"}):
        client.post(f"/lists/{lst['id']}/items", json=title, headers=headers).raise_for_status()
    client.post(f"/users/{blocked_id}/block", headers=headers).raise_for_status()


def _exported(user_id: int) -> dict:
    """What the account's export would hold, without the pictures' names and the dates an import doesn't set."""
    with SessionLocal() as db:
        user = db.get(User, user_id)
        entries = export_library.library(export_library.library_entries(user, db))
        parts = {
            "library": sorted(entries, key=lambda row: row["title"]),
            "lists": export_data.lists(user, db),
            "reviews": export_data.reviews(user, db),
            "blocks": export_data.social(user, db)["blocked_users"],
        }
        profile = export_data.profile(user)
    parts["pictures"] = [profile["avatar"], profile["background"]]
    for row in parts["library"]:
        row.pop("updated_at")
        parts["pictures"] += [row.pop("poster"), row.pop("backdrop"), *(s.pop("image") for s in row["episode_stills"])]
    return parts


@pytest.fixture
def moved(client, alice, bob, make_user):
    """alice's archive, and bob, both allowed everything the archive holds."""
    carol, _ = make_user("carol")
    for user, _headers in (alice, bob):
        _set_premium(user["id"])
        commit_elsewhere(ReviewWhitelist(user_id=user["id"]))
    _fill_account(client, alice[1], blocked_id=carol["id"])
    _date_everything_long_ago(alice[0]["id"])
    with SessionLocal() as db:
        return export.build_export(db.get(User, alice[0]["id"]), db)


def test_everything_the_owner_made_comes_back_the_same(alice, bob, moved):
    summary = run_import(bob[0]["id"], moved)
    before, after = _exported(alice[0]["id"]), _exported(bob[0]["id"])
    pictures = after.pop("pictures")
    assert len(pictures) == len(before.pop("pictures")) == 7
    assert [p is None for p in pictures] == [False, False, True, True, False, False, False]
    assert after == before
    assert datetime.fromisoformat(after["library"][0]["added_at"]) == _LONG_AGO
    counted = ("library_entries", "lists", "list_items", "reviews", "blocks", "pictures")
    assert [summary[key] for key in counted] == [2, 1, 2, 1, 1, 5]
    assert [n for key, n in summary.items() if key.endswith("_skipped")] == [0] * 7


def test_a_second_import_adds_nothing(bob, moved):
    run_import(bob[0]["id"], moved)
    once = _exported(bob[0]["id"])
    summary = run_import(bob[0]["id"], moved)
    assert _exported(bob[0]["id"]) == once
    assert {key: n for key, n in summary.items() if n} == {"library_skipped": 2}


def test_the_archive_names_no_picture_it_does_not_carry(moved):
    """The import looks each uploaded picture up by the name the JSON gives."""
    from renar_backend.users import archive_reader

    library = json.loads(archive_reader.read(moved, ("library.json",))["library.json"])
    names = tuple(row[kind] for row in library for kind in ("poster", "backdrop") if row[kind])
    assert set(archive_reader.read(moved, names)) == set(names)
    assert len(names) == 2
