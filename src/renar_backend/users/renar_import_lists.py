#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:41.677130
Revised: 2026/12/23 14:19:50.073622

The lists part of a Renar-export import (lists.json). A list goes into the
account's list of the same name (the one made at the same moment, when several
share it) and adds the titles it lacks, after those already there; otherwise it
becomes a new list with its order and dates. So a second import adds nothing.
"""

import logging
from collections import Counter
from datetime import datetime

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..list_locks import lock_list_for_add
from ..models import List, ListItem, Title
from ..schemas.lists import MAX_ITEMS_PER_LIST
from .import_limits import list_name, log_dropped
from .import_readers import json_objects, written_dates
from .renar_import_run import ImportRun, require_account
from .renar_import_titles import named_title

_log = logging.getLogger(__name__)


class _ListImport:
    """One export's lists into the run's account."""

    def __init__(self, db: Session, run: ImportRun) -> None:
        self.db = db
        self.run = run
        self.dropped: Counter[str] = Counter()
        self.filled: set[int] = set()  # lists a row of this file already went into

    def import_row(self, row: dict) -> None:
        name = list_name(row.get("name"))
        if not name:
            self.dropped["lists without a name"] += 1
            self.run.summary["lists_skipped"] += 1
            return
        # Before the lock: a title may wait on its catalog, and the user's own add must not wait behind it.
        title_ids = self._title_ids(json_objects(row.get("items")))
        require_account(self.db, self.run.user_id)
        lst = self._target(name, row)
        if not lock_list_for_add(self.db, lst):
            _log.info("list id=%s was deleted during the import; its items are left out", lst.id)
            self._skip_items("items of a list deleted during the import", len(title_ids))
            return
        self.filled.add(lst.id)
        self._add_items(lst, title_ids)
        self.db.commit()

    def _skip_items(self, reason: str, count: int) -> None:
        if count:
            self.dropped[reason] += count
            self.run.summary["list_items_skipped"] += count

    def _title_ids(self, items: list[dict]) -> list[int]:
        """The items' titles in list order, each once."""
        self._skip_items("items past the most a list holds", len(items[MAX_ITEMS_PER_LIST:]))
        kept = items[:MAX_ITEMS_PER_LIST]
        found = [self._title_id(item) for item in kept]
        self._skip_items("items without a usable title", found.count(None))
        return list(dict.fromkeys(title_id for title_id in found if title_id is not None))

    def _title_id(self, item: dict) -> int | None:
        """One item's title. Commits, so no title stays locked while the next one's catalog answers."""
        title = named_title(self.db, item, self.run, dropped=self.dropped)
        self.db.commit()
        return title.id if title is not None else None

    def _still_there(self, title_ids: list[int]) -> list[int]:
        """The titles the title cleanup hasn't deleted since they were found, locked against it."""
        query = select(Title.id).where(Title.id.in_(title_ids)).order_by(Title.id)
        there = set(self.db.scalars(query.with_for_update(key_share=True)))
        kept = [title_id for title_id in title_ids if title_id in there]
        self._skip_items("items whose title was deleted during the import", len(title_ids) - len(kept))
        return kept

    def _target(self, name: str, row: dict) -> List:
        dates = written_dates(row)
        lst = self._same_name(name, dates["created_at"])
        if lst is None:
            lst = List(user_id=self.run.user_id, name=name, **dates)
            self.db.add(lst)
            self.db.flush()
            self.run.summary["lists"] += 1
        return lst

    def _same_name(self, name: str, made_at: datetime | None) -> List | None:
        """The account's list to fill: of those with the name that no other row
        went into, the one made at ``made_at``, else the oldest."""
        query = self.db.query(List).filter(List.user_id == self.run.user_id, List.name == name)
        free = [lst for lst in query.order_by(List.created_at, List.id) if lst.id not in self.filled]
        return min(free, key=lambda lst: lst.created_at != made_at, default=None)

    def _add_items(self, lst: List, title_ids: list[int]) -> None:
        """Add the titles the list lacks, under its lock and up to the cap. No commit."""
        held = {item.title_id for item in lst.items}
        lacking = self._still_there([title_id for title_id in title_ids if title_id not in held])
        room = MAX_ITEMS_PER_LIST - len(held)
        self._skip_items("items past the most a list holds", len(lacking[room:]))
        first = max((item.position for item in lst.items), default=-1) + 1
        for position, title_id in enumerate(lacking[:room], first):
            self.db.add(ListItem(list_id=lst.id, title_id=title_id, position=position))
        self.run.summary["list_items"] += len(lacking[:room])


def import_lists(db: Session, rows: list[dict], run: ImportRun) -> None:
    """Restore the export's lists, each committed on its own."""
    run.report(stage="Importing lists", done=0, total=len(rows))
    job = _ListImport(db, run)
    for n, row in enumerate(rows, 1):
        job.import_row(row)
        run.report(done=n)
    log_dropped(run.user_id, "lists", job.dropped)
