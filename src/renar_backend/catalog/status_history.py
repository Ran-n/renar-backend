#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.291285
Revised: 2026/12/15 02:31:42.035227

Reading and dating a library entry's status history (status_changes, item 58).

The rows are written by a trigger on media_items; this module only reads
them and sets the dates that imports cannot know. An import must not invent
a moment: a status it sets is dated "unknown" (NULL), unless the file says
when. Rows are ordered by id, which follows the order they were written in.
"""

import logging
from collections.abc import Iterable
from datetime import datetime

from sqlalchemy import func
from sqlalchemy.orm import Session

from ..models import StatusChange, WatchStatus

_log = logging.getLogger(__name__)


def history_newest_first(db: Session, item_id: int, limit: int | None = None, *, offset: int = 0) -> list[StatusChange]:
    """The entry's status rows, newest first. The dateless row sorts last
    because the rows written earliest hold the smallest ids."""
    query = (
        db.query(StatusChange)
        .filter(StatusChange.media_item_id == item_id)
        .order_by(StatusChange.id.desc())
        .offset(offset)
    )
    if limit is not None:
        query = query.limit(limit)
    return query.all()


def date_latest_status(db: Session, item_id: int, when: datetime | None) -> None:
    """Date the status an import just set.

    With a moment, the entry's newest row gets it. With None, every row this
    transaction wrote for the entry loses its date: an import can set one
    status several times in one flush (insert, then a status change), and
    each of those is a guess. Rows written by earlier transactions keep
    their dates. The rows are picked by time (the trigger stamps them with
    clock_timestamp()), so a status the owner sets on that same entry while
    this transaction is open loses its date too: accepted, as it takes the
    owner editing the entry the import is writing, and only the date goes.
    No commit.
    """
    if when is None:
        db.flush()  # the trigger's rows for this transaction must exist before they are dated
        db.query(StatusChange).filter(
            StatusChange.media_item_id == item_id,
            StatusChange.changed_at >= func.transaction_timestamp(),
        ).update({StatusChange.changed_at: None}, synchronize_session="fetch")
        return
    newest = (
        db.query(StatusChange).filter(StatusChange.media_item_id == item_id).order_by(StatusChange.id.desc()).first()
    )
    if newest is None:
        _log.warning("no status row to date for entry %s", item_id)
        return
    newest.changed_at = when


def replace_history(db: Session, item_id: int, rows: Iterable[tuple[WatchStatus, datetime | None]]) -> None:
    """Replace the entry's whole history with `rows`, given oldest first: the
    ids follow the list, so the newest row has the highest id. Used by the
    Renar import for an entry it creates. No commit."""
    db.query(StatusChange).filter(StatusChange.media_item_id == item_id).delete(synchronize_session="fetch")
    for status, changed_at in rows:
        db.add(StatusChange(media_item_id=item_id, status=status, changed_at=changed_at))
    db.flush()
