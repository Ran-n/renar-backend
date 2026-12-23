#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:31:10.906911
Revised: 2026/12/23 14:19:50.359855

How known a title was at the moment somebody added it: how many Renar users
already tracked it, and how many TMDB votes it had. Taken once, when the entry is
made, because neither can be worked out later for certain (TMDB keeps no
history). Every place that creates a library entry calls take_add_snapshot.
"""

from typing import TypedDict

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from ..models import LibraryEntry, Title


class AddSnapshot(TypedDict):
    """The LibraryEntry columns a snapshot fills. No votes: a book, a title
    TMDB doesn't have, or one it hasn't answered for yet."""

    renar_trackers_at_add: int
    tmdb_votes_at_add: int | None


def take_add_snapshot(db: Session, title: Title, user_id: int) -> AddSnapshot:
    """The two numbers for an entry about to be written. Locks the title until the
    transaction ends, so two people adding it at once count each other; calls
    nothing outside the database. ``user_id``'s own entry never counts, whether
    or not it has been flushed already."""
    db.execute(select(Title.id).where(Title.id == title.id).with_for_update(key_share=True))
    others = select(func.count(LibraryEntry.id)).where(
        LibraryEntry.title_id == title.id, LibraryEntry.user_id != user_id
    )
    trackers = db.scalar(others)
    return {"renar_trackers_at_add": trackers, "tmdb_votes_at_add": title.tmdb_vote_count}
