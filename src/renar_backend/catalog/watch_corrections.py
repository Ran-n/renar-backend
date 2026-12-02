#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:28:22.307738
Revised: 2026/12/01 10:28:39.496836

Item 63: a watched episode counts its own runtime, not its show's.

The triggers in db_triggers.py keep users.total_watch_minutes equal to the
base (every watched episode at the show's runtime) plus one correction per
watched episode whose own runtime is known. These expressions compute the
same corrections for the Python-side totals (stats and social), so both
paths agree with the column.
"""

from sqlalchemy import and_, func, select
from sqlalchemy.orm import Session

from ..constants import DEFAULT_EPISODE_RUNTIME
from ..models import Episode, EpisodeWatch, LibraryEntry, Title


def _episode_correction():
    """Own runtime minus the show's effective runtime, for one episode row."""
    return Episode.runtime_minutes - func.coalesce(Title.runtime_minutes, DEFAULT_EPISODE_RUNTIME)


def _watched_episode_on():
    return and_(
        Episode.title_id == LibraryEntry.title_id,
        Episode.season == EpisodeWatch.season,
        Episode.episode_number == EpisodeWatch.episode,
    )


def corrections_expr():
    """Correlated scalar subquery: the corrections of one LibraryEntry row.
    The enclosing query must join Title (its runtime is the reference)."""
    return (
        select(func.coalesce(func.sum(_episode_correction()), 0))
        .select_from(EpisodeWatch)
        .join(Episode, _watched_episode_on())
        .where(EpisodeWatch.media_item_id == LibraryEntry.id, Episode.runtime_minutes.isnot(None))
        .scalar_subquery()
    )


def corrections_by_item(db: Session, user_id: int | None = None) -> dict[int, int]:
    """{library entry id: correction minutes} for the entries that have any."""
    query = (
        select(EpisodeWatch.media_item_id, func.sum(_episode_correction()))
        .select_from(EpisodeWatch)
        .join(LibraryEntry, EpisodeWatch.media_item_id == LibraryEntry.id)
        .join(Title, LibraryEntry.title_id == Title.id)
        .join(Episode, _watched_episode_on())
        .where(Episode.runtime_minutes.isnot(None))
        .group_by(EpisodeWatch.media_item_id)
    )
    if user_id is not None:
        query = query.where(LibraryEntry.user_id == user_id)
    return {int(item_id): int(total) for item_id, total in db.execute(query).all()}
