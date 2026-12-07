#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:44:26.185013
Revised: 2026/12/07 15:39:14.034294

Shared fixtures for the item-63 correction scenario tests.
"""

import uuid

from renar_backend.models import Episode, EpisodeWatch, LibraryEntry, MediaType, Title, User, WatchStatus
from renar_backend.routers.stats import _total_watch_minutes_by_user


def make_user(db) -> User:
    token = uuid.uuid4().hex[:10]
    user = User(username=f"corr_{token}", email=f"corr_{token}@example.com", password_hash="x", language="en")
    db.add(user)
    db.flush()
    return user


def make_show(db, name: str, runtime: int | None, *, episodes: list[int | None]) -> Title:
    token = uuid.uuid4().hex[:10]
    title = Title(
        media_type=MediaType.tv_show,
        title=f"{name} {token}",
        title_key=f"{name}-{token}".lower(),
        runtime_minutes=runtime,
        total_episodes=len(episodes),
    )
    db.add(title)
    db.flush()
    for number, own in enumerate(episodes, start=1):
        db.add(Episode(title_id=title.id, season=1, episode_number=number, runtime_minutes=own))
    db.flush()
    return title


def make_entry(db, user: User, title: Title, *, status=WatchStatus.watching) -> LibraryEntry:
    item = LibraryEntry(user_id=user.id, title_id=title.id, status=status, episodes_watched=0)
    db.add(item)
    db.flush()
    return item


def make_watches(db, item: LibraryEntry, *numbers: int) -> None:
    for number in numbers:
        db.add(EpisodeWatch(media_item_id=item.id, season=1, episode=number))
    item.episodes_watched = (item.episodes_watched or 0) + len(numbers)
    db.flush()


def assert_agrees(db, user: User) -> None:
    db.flush()
    # a request reads fresh rows: drop cached title_ref links that a relink or merge just changed
    db.expire_all()
    stored = db.query(User.total_watch_minutes).filter(User.id == user.id).scalar()
    expected = _total_watch_minutes_by_user(db, user.id).get(user.id, 0)
    assert stored == expected, f"trigger total {stored} != recomputed {expected}"
