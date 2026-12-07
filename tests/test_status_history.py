#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.339959
Revised: 2026/12/07 15:39:18.061092

Status history (item 58): every status a library entry has had, with the
moment it got it, written by the trigger on media_items and read through
GET /media/{id}/status-history.
"""

import pytest
from sqlalchemy import select, update

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, StatusChange, User, WatchStatus
from renar_backend.users import accounts

pytestmark = pytest.mark.regression


def _film(client, headers, **overrides) -> dict:
    payload = {"media_type": "film", "title": "Heat"}
    payload.update(overrides)
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _show(client, headers, **overrides) -> dict:
    payload = {"media_type": "tv_show", "title": "Dark", "total_episodes": 2}
    payload.update(overrides)
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_status(client, headers, item_id: int, *, status: str) -> None:
    r = client.patch(f"/media/{item_id}", json={"status": status}, headers=headers)
    assert r.status_code == 200, r.text


def _history(client, headers, item_id: int, **params) -> list[dict]:
    r = client.get(f"/media/{item_id}/status-history", params=params, headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def _sequence(rows: list[dict]) -> list[str]:
    """Statuses oldest first, as the rows were written."""
    return [row["status"] for row in reversed(rows)]


def test_adding_a_title_records_its_first_status_with_a_moment(client, alice):
    _, headers = alice
    item = _film(client, headers, status="watching")
    rows = _history(client, headers, item["id"])
    assert _sequence(rows) == ["watching"]
    assert rows[0]["changed_at"] is not None


def test_watch_drop_resume_gives_three_dated_rows_newest_first(client, alice):
    _, headers = alice
    item = _film(client, headers)
    _set_status(client, headers, item["id"], status="watching")
    _set_status(client, headers, item["id"], status="dropped")
    _set_status(client, headers, item["id"], status="watching")
    rows = _history(client, headers, item["id"])
    assert _sequence(rows) == ["want_to_watch", "watching", "dropped", "watching"]
    assert all(row["changed_at"] is not None for row in rows)
    stamps = [row["changed_at"] for row in reversed(rows)]
    assert stamps == sorted(stamps)  # clock_timestamp keeps the order


def test_setting_the_same_status_again_adds_no_row(client, alice):
    _, headers = alice
    item = _film(client, headers, status="watching")
    _set_status(client, headers, item["id"], status="watching")
    assert len(_history(client, headers, item["id"])) == 1


def test_every_status_changes_to_every_other(client, alice):
    _, headers = alice
    statuses = ["want_to_watch", "watching", "paused", "completed", "dropped"]
    item = _film(client, headers, status=statuses[0])
    for status in statuses[1:]:
        _set_status(client, headers, item["id"], status=status)
    assert _sequence(_history(client, headers, item["id"])) == statuses


def test_completing_a_show_by_its_last_episode_is_recorded(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    assert _sequence(_history(client, headers, show["id"])) == ["want_to_watch", "watching", "completed"]


def test_unmarking_a_completed_show_records_its_revival(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": False}, headers=headers)
    rows = _history(client, headers, show["id"])
    assert _sequence(rows)[-2:] == ["completed", "watching"]


def test_deleting_the_entry_deletes_its_history(client, alice):
    _, headers = alice
    item = _film(client, headers, status="watching")
    assert client.delete(f"/media/{item['id']}", headers=headers).status_code == 204
    with SessionLocal() as db:
        assert db.execute(select(StatusChange)).all() == []


def test_deleting_the_account_deletes_its_history(client, alice):
    user, headers = alice
    _film(client, headers, status="watching")
    with SessionLocal() as db:
        accounts.delete_account(db.get(User, user["id"]), db)
        db.commit()
        assert db.execute(select(StatusChange)).all() == []


def test_a_bulk_sql_update_of_the_status_is_recorded_too(client, alice):
    user, headers = alice
    item = _film(client, headers)
    with SessionLocal() as db:
        db.execute(update(LibraryEntry).where(LibraryEntry.user_id == user["id"]).values(status=WatchStatus.dropped))
        db.commit()
    assert _sequence(_history(client, headers, item["id"])) == ["want_to_watch", "dropped"]


def test_another_users_entry_is_not_found(client, alice, bob):
    _, a = alice
    _, b = bob
    item = _film(client, a, status="watching")
    assert client.get(f"/media/{item['id']}/status-history", headers=b).status_code == 404


def test_unknown_entry_is_not_found(client, alice):
    _, headers = alice
    assert client.get("/media/999999/status-history", headers=headers).status_code == 404


def test_signed_out_is_unauthorized(client, alice):
    _, headers = alice
    item = _film(client, headers)
    assert client.get(f"/media/{item['id']}/status-history").status_code == 401


def test_paging_takes_a_slice_newest_first(client, alice):
    _, headers = alice
    item = _film(client, headers)
    _set_status(client, headers, item["id"], status="watching")
    _set_status(client, headers, item["id"], status="completed")
    page = _history(client, headers, item["id"], limit=1, offset=1)
    assert _sequence(page) == ["watching"]


def test_paging_limits_are_checked(client, alice):
    _, headers = alice
    item = _film(client, headers)
    assert client.get(f"/media/{item['id']}/status-history?limit=0", headers=headers).status_code == 422
    assert client.get(f"/media/{item['id']}/status-history?limit=201", headers=headers).status_code == 422
    assert client.get(f"/media/{item['id']}/status-history?offset=-1", headers=headers).status_code == 422


@pytest.mark.parametrize("seed", range(8))
def test_any_sequence_of_statuses_gives_that_sequence_without_repeats(client, alice, seed):
    """For any sequence of status sets, the history is the sequence with the
    consecutive repeats dropped, each row dated and in order."""
    import random

    rng = random.Random(seed)
    statuses = ["want_to_watch", "watching", "paused", "completed", "dropped"]
    _, headers = alice
    item = _film(client, headers)
    chosen = [rng.choice(statuses) for _ in range(25)]
    for status in chosen:
        _set_status(client, headers, item["id"], status=status)
    expected = ["want_to_watch"]
    for status in chosen:
        if status != expected[-1]:
            expected.append(status)
    rows = _history(client, headers, item["id"], limit=200)
    assert _sequence(rows) == expected
    stamps = [row["changed_at"] for row in reversed(rows)]
    assert stamps == sorted(stamps)
