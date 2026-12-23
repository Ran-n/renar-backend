#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:08.957043
Revised: 2026/12/23 15:00:41.802254

The daily cleanup of stub titles (item 84's title_gc). A stub is a title
that an answer showed (catalog/title_seen.py) and no one has kept: no library
entry, comment, review, list item, episode rating, redirect into it, nor a
book <-> screen link to a title someone has. It is deleted once it was last
seen (or created, when never seen) 30 days ago, in batches of 1000, with the
rows that hang off a title and have no cascade (cached TMDB payloads,
episodes, genres, people, companies, networks, countries). Its editions,
authors and links go with it through the database's own cascades. People no
title links go the same way, in their own batches, once no answer has named
them for 30 days either (a credits answer gives out person ids without
linking them), or at once when they were never marked seen.

Each batch locks its rows and checks the references again before deleting,
so a library entry, comment or redirect committed since the selection keeps
its title. A request that finds a title to reference locks it for its own
transaction first (catalog/titles.py lock_for_reference), so the batch waits
for that request and then sees its reference; a title the batch got to first
is reported gone and the request creates it as new.
"""

from datetime import datetime, timedelta

from sqlalchemy import delete, exists, func, or_, select
from sqlalchemy.orm import Session

from ..badge_models import UserBadge
from ..models import (
    Comment,
    Episode,
    EpisodeRatingAggregate,
    LibraryEntry,
    ListItem,
    Person,
    Review,
    Title,
    TitleAdaptation,
    TitlePerson,
    TitleRedirect,
    TmdbCache,
    title_companies,
    title_countries,
    title_genres,
    title_networks,
    utcnow,
)

GRACE = timedelta(days=30)
BATCH = 1000

# Every table whose rows name a title by title_id. A title one of them names is kept.
_REFERENCING = (LibraryEntry, Comment, Review, ListItem, EpisodeRatingAggregate, UserBadge)


def _referenced_by(title_column):
    """True when some row of a kept table, or a redirect, names the title in
    ``title_column``."""
    direct = [exists().where(model.title_id == title_column) for model in _REFERENCING]
    return or_(*direct, exists().where(TitleRedirect.new_id == title_column))


def _linked_to_referenced(title_id_column):
    """A book <-> screen link (item 75) whose other side is referenced keeps
    its own title, so the link is a reference from both ends."""
    return or_(
        exists().where(
            TitleAdaptation.source_title_id == title_id_column,
            _referenced_by(TitleAdaptation.adaptation_title_id),
        ),
        exists().where(
            TitleAdaptation.adaptation_title_id == title_id_column,
            _referenced_by(TitleAdaptation.source_title_id),
        ),
    )


def _stale_titles(now: datetime):
    """Unreferenced titles not seen in GRACE, oldest first."""
    return (
        select(Title.id)
        .where(
            func.coalesce(Title.last_seen_at, Title.created_at) < now - GRACE,
            ~_referenced_by(Title.id),
            ~_linked_to_referenced(Title.id),
        )
        .order_by(Title.id)
    )


def _delete_title_batch(db: Session, stale, ids: list[int]) -> int:
    """Delete those of ``ids`` still stale (locked, then checked again) and the
    rows that hang off them without a cascade; the database cascades the rest.
    The check is a statement of its own after the lock, so it sees every
    reference committed before the lock was taken; a later one waits for it."""
    db.execute(select(Title.id).where(Title.id.in_(ids)).order_by(Title.id).with_for_update())
    ids = list(db.scalars(stale.where(Title.id.in_(ids))))
    db.execute(delete(TmdbCache).where(TmdbCache.title_id.in_(ids)))
    db.execute(delete(Episode).where(Episode.title_id.in_(ids)))
    db.execute(delete(TitlePerson).where(TitlePerson.title_id.in_(ids)))
    for link in (title_genres, title_companies, title_networks, title_countries):
        db.execute(delete(link).where(link.c.title_id.in_(ids)))
    db.execute(delete(Title).where(Title.id.in_(ids)).execution_options(synchronize_session=False))
    return len(ids)


def _stale_people(now: datetime):
    """People no title links and no answer named in GRACE."""
    return (
        select(Person.id)
        .where(
            ~exists().where(TitlePerson.person_id == Person.id),
            or_(Person.last_seen_at.is_(None), Person.last_seen_at < now - GRACE),
        )
        .order_by(Person.id)
    )


def _delete_person_batch(db: Session, stale, ids: list[int]) -> int:
    ids = list(db.scalars(stale.where(Person.id.in_(ids)).with_for_update(of=Person)))
    db.execute(delete(Person).where(Person.id.in_(ids)).execution_options(synchronize_session=False))
    return len(ids)


def _purge_in_batches(db: Session, stale, delete_batch) -> int:
    """Delete batch after batch until the selection is empty; each batch is
    one transaction, so a failure leaves the earlier batches deleted."""
    total = 0
    while ids := list(db.scalars(stale.limit(BATCH))):
        total += delete_batch(db, stale, ids)
        db.commit()
    return total


def purge_unreferenced_titles(db: Session, *, now: datetime | None = None) -> tuple[int, int]:
    """Delete the stale stub titles, then the people no title references.
    Returns (titles deleted, people deleted)."""
    moment = now or utcnow()
    titles = _purge_in_batches(db, _stale_titles(moment), _delete_title_batch)
    people = _purge_in_batches(db, _stale_people(moment), _delete_person_batch)
    return titles, people
