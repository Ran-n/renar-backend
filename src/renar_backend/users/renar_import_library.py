#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.256803
Revised: 2026/12/23 14:19:50.043770

The library part of a Renar-export import (library.json). Each row is matched
to the entry the account already tracks, or becomes a new one with the date it
was added; its link and status history come back with it, and so do its watches
(renar_import_watches.py) and, for a book, its pages, authors and edition
(renar_import_books.py). The pictures its rows name are handed back to the
caller, which restores them last (renar_import_pictures.py).

An existing entry is never overwritten: it is filled where it is empty and
extended with the watches it lacks, so importing a file twice adds nothing.
An import corrects two statuses (see _sync_progress). A completed show that is
still airing becomes watching: the app never keeps that state (catalog/progress.py).
An entry whose aired episodes are all watched gets caught_up_status, unless it is
dropped or paused: completed for an ended show; for an airing show, a completed or
want-to-watch entry becomes watching and any other status stays as it is.
"""

import logging
from collections import Counter
from dataclasses import dataclass
from datetime import datetime

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..catalog.entry_snapshot import take_add_snapshot
from ..catalog.progress import caught_up_status, regular_episode_count, show_is_airing
from ..catalog.status_history import date_latest_status, replace_history
from ..catalog.titles import TitleSpec, title_key_of
from ..database import constraint_failure, is_unique_violation
from ..models import EpisodeWatch, LibraryEntry, MediaType, Title, WatchStatus
from . import renar_import_books, renar_import_refs
from .import_limits import entry_url, log_dropped, notes_text, title_name, valid_rating, year_value
from .import_readers import bounded_repr, past_stamp, utc_stamp
from .renar_import_pictures import PictureSlot, entry_pictures
from .renar_import_run import ImportRun, require_account, screen_title
from .renar_import_watches import WatchImport, rating_of

_log = logging.getLogger(__name__)

# A file's status history is read as far as this many rows; the export writes
# one row per status change, so a real library stays far below it.
MAX_STATUS_HISTORY_ROWS = 500


def _reconcile_library_entry(entry: LibraryEntry, incoming: dict) -> bool:
    """Fill gaps on an already-tracked entry; never overwrite what's there."""
    changed = False
    if incoming.get("is_favorite") is True and not entry.is_favorite:  # JSON true only: "false" is not a favourite
        entry.is_favorite = True
        changed = True
    rating, notes = valid_rating(incoming.get("rating")), notes_text(incoming.get("notes"))
    if entry.rating is None and rating is not None:
        entry.rating = rating
        changed = True
    if not entry.notes and notes:
        entry.notes = notes
        changed = True
    return changed


def _sync_progress(item: LibraryEntry, db: Session) -> None:
    if item.status == WatchStatus.completed and show_is_airing(item.title_ref):
        # an export from before airing shows stopped auto-completing (see
        # catalog/progress.py) — an airing show is in progress, not finished
        item.status = WatchStatus.watching
    watches = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id).all()
    if not watches:
        return
    item.episodes_watched = len(watches)
    last = max(watches, key=lambda w: (w.season, w.episode))
    item.current_season, item.current_episode = last.season, last.episode
    if (
        item.total_episodes
        and regular_episode_count(watches) >= item.total_episodes
        and item.status not in (WatchStatus.dropped, WatchStatus.paused)
    ):
        item.status = caught_up_status(item)


def _status_history_rows(row: dict, status: WatchStatus) -> list[tuple[WatchStatus, datetime | None]]:
    """The status rows to store for a new entry, oldest first. The export
    writes them newest first, dateless row last; a file without the key gets
    one dateless row for the entry's status. Unknown statuses are skipped and
    logged; an unreadable date keeps its row, dateless, and is logged."""
    history = row.get("status_history")
    if not isinstance(history, list) or not history:
        return [(status, None)]
    rows: list[tuple[WatchStatus, datetime | None]] = []
    for raw in history[:MAX_STATUS_HISTORY_ROWS]:
        try:
            row_status = WatchStatus(raw["status"])
        except (KeyError, TypeError, ValueError):
            _log.info("status history row with an unknown status skipped: %s", bounded_repr(raw))
            continue
        changed_at = utc_stamp(raw.get("changed_at"))
        if raw.get("changed_at") and changed_at is None:
            _log.info("status history row with an unreadable date kept without one: %s", bounded_repr(raw))
        rows.append((row_status, changed_at))
    return list(reversed(rows)) or [(status, None)]


class _LibraryIndex:
    """The user's entries by TMDB id (a book's by its Open Library work) and
    by name, to find the one an export row belongs to. A name alone only
    decides when one side has no id: two titles with different ids may share
    a name (a remake, two books called "Emma"), and merging them would lose one."""

    def __init__(self, db: Session, user_id: int):
        self._by_tmdb: dict[tuple[str, int], int] = {}
        self._by_work: dict[str, int] = {}
        self.by_title: dict[int, int] = {}
        self._by_name: dict[tuple[str, str], int] = {}
        self._unmatched_by_name: dict[tuple[str, str], int] = {}
        rows = (
            db.query(LibraryEntry.id, Title)
            .join(Title, LibraryEntry.title_id == Title.id)
            .filter(LibraryEntry.user_id == user_id)
        )
        for entry_id, title in rows:
            self.add(entry_id, title)

    def add(self, entry_id: int, title: Title) -> None:
        self.by_title[title.id] = entry_id
        kind = title.media_type.value
        name = (kind, title.title_key or title_key_of(title.title))
        self._by_name[name] = entry_id
        if title.tmdb_id:
            self._by_tmdb[kind, title.tmdb_id] = entry_id
        elif title.openlibrary_work_id:
            self._by_work[title.openlibrary_work_id] = entry_id
        else:
            self._unmatched_by_name[name] = entry_id

    def find(self, kind: MediaType, external_id: int | str | None, name: str) -> int | None:
        """``external_id`` is a film's or show's tmdb_id, a book's work id."""
        key = (kind.value, title_key_of(name))
        if not external_id:
            return self._by_name.get(key)
        found = (
            self._by_work.get(external_id) if kind == MediaType.book else self._by_tmdb.get((kind.value, external_id))
        )
        return found or self._unmatched_by_name.get(key)


def _row_kind(row: object) -> tuple[MediaType, WatchStatus] | None:
    """The row's media type and status, None when either is missing or unknown."""
    if not isinstance(row, dict):
        return None
    media_type = renar_import_refs.title_ref(row).media_type
    try:
        status = WatchStatus(row.get("status"))
    except (TypeError, ValueError):
        return None
    return (media_type, status) if media_type is not None else None


@dataclass(frozen=True)
class _LibraryRow:
    """One library row of the export, read into the values its entry needs."""

    row: dict
    media_type: MediaType
    status: WatchStatus
    name: str
    external_id: int | str | None
    tmdb_id: int | None
    rating: int | None
    url: str | None


class _LibraryImport:
    """The state of one library import pass: the index of entries the user
    already tracks, and what the pass has touched."""

    def __init__(self, db: Session, run: ImportRun) -> None:
        self.db = db
        self.run = run
        self.index = _LibraryIndex(db, run.user_id)
        self.touched_items: set[int] = set()
        self.dropped: Counter[str] = Counter()
        self.editions = renar_import_books.EditionRestorer(self.dropped)
        self.watches = WatchImport(db, run, self.dropped)
        self.pictures: list[PictureSlot] = []

    def import_all(self, rows: list[dict]) -> None:
        for n, row in enumerate(rows, 1):
            if n % 50 == 0:
                self.run.report(done=n)
            self._import_row(row)
        log_dropped(self.run.user_id, "library", self.dropped)
        self._sync_touched()

    def _skip(self, reason: str) -> None:
        self.dropped[reason] += 1
        self.run.summary["library_skipped"] += 1

    def _read_row(self, row: dict) -> _LibraryRow | None:
        """The row read into its values, None (and counted) when it names no usable title."""
        kind = _row_kind(row)
        if kind is None:
            self._skip("rows without a known media type and status")
            return None
        media_type, status = kind
        ref = renar_import_refs.title_ref(row)
        name = title_name(row.get("title"))
        external_id = ref.work_id if media_type == MediaType.book else ref.tmdb_id
        if not name and external_id is None:
            self._skip("rows with neither a title nor a usable ref")
            return None
        rating, url = rating_of(row, self.dropped), self._url(row)
        return _LibraryRow(row, media_type, status, name, external_id, ref.tmdb_id, rating, url)

    def _url(self, row: dict) -> str | None:
        url = entry_url(row.get("url"))
        if url is None and row.get("url"):
            self.dropped["links that aren't text or are too long"] += 1
        return url

    def _import_row(self, row: dict) -> None:
        item = self._read_row(row)
        if item is None:
            return
        item_id, existed = self._entry_id(item)
        if item_id is None:  # the refusal was counted where it happened
            return
        entry = self.db.get(LibraryEntry, item_id, with_for_update=True)
        if entry is None:
            _log.info("library entry id=%s deleted during import; skipping its row", item_id)
            self.run.summary["library_skipped"] += 1
            return
        filled = self._fill_existing(entry, item) if existed else False
        self._add_children(item_id, row, filled=filled, existed=existed)
        self.db.commit()
        self.pictures += entry_pictures(row, item_id, item.media_type)

    def _add_children(self, item_id: int, row: dict, *, filled: bool, existed: bool) -> None:
        """Add the row's watches and grades, and count what changed: an entry the account
        already had is updated when anything in it did, skipped when nothing did."""
        episodes = self.watches.episodes(item_id, row.get("episode_watches"))
        events = self.watches.events(item_id, row.get("watch_events"))
        seasons = self.watches.seasons(item_id, row.get("season_ratings"))
        self.run.summary["episodes"] += episodes
        if filled or episodes or not existed:  # a new entry too: its status may need the airing correction
            self.touched_items.add(item_id)
        if existed:
            changed = filled or episodes or events or seasons
            self.run.summary["library_updated" if changed else "library_skipped"] += 1

    def _entry_id(self, item: _LibraryRow) -> tuple[int | None, bool]:
        """The entry the row belongs to, and whether the account already had it; None when the row
        is left out (counted where it was refused)."""
        found = self.index.find(item.media_type, item.external_id, item.name)
        if found is not None:
            return found, True
        title = self._title(item)
        if title is None:
            self._skip("books whose work Open Library no longer has and that have no title")
            return None, False
        # a work Open Library merged into another resolves to a title the user may already have
        found = self.index.by_title.get(title.id)
        if found is not None:
            return found, True
        return self._add_entry(item, title)

    def _title(self, item: _LibraryRow) -> Title | None:
        if item.media_type == MediaType.book:
            return renar_import_books.book_title(self.db, item.row, item.name, dropped=self.dropped)
        spec = TitleSpec(item.media_type, tmdb_id=item.tmdb_id, title=item.name, year=year_value(item.row.get("year")))
        return screen_title(self.db, spec, self.run)

    def _add_entry(self, item: _LibraryRow, title: Title) -> tuple[int | None, bool]:
        """A new entry for the row; or, when the user added the same title through the app during
        this import (a race on uq_user_title), the entry they made, reconciled as an existing one."""
        is_book = item.media_type == MediaType.book
        entry = LibraryEntry(
            user_id=self.run.user_id,
            title_id=title.id,
            status=item.status,
            rating=item.rating,
            notes=notes_text(item.row.get("notes")) or None,
            url=item.url,
            is_favorite=item.row.get("is_favorite") is True,
            created_at=past_stamp(item.row.get("added_at")),
            **(renar_import_books.progress(item.row, self.dropped) if is_book else {}),
        )
        self.db.add(entry)
        entry.title_ref = title
        if is_book:
            self.editions.restore(self.db, entry, item.row)
        for column, value in take_add_snapshot(self.db, title, self.run.user_id).items():
            setattr(entry, column, value)
        title_id = title.id  # read before the rollback below, which expires the title
        try:
            self.db.flush()
        except IntegrityError as exc:
            self.db.rollback()
            self.run.refreshed_titles.discard(title_id)  # the rollback undid this run's refresh of the title
            require_account(self.db, self.run.user_id)  # raises when the account was deleted mid-run
            if is_unique_violation(exc, "uq_user_title"):
                return self._reconcile_race(title, title_id)
            _log.warning("a library row was refused by a constraint and left out: %s", constraint_failure(exc))
            self._skip("rows the database refused on a constraint")  # a failed row, as TV Time counts it
            return None, False
        replace_history(self.db, entry.id, _status_history_rows(item.row, item.status))
        self.index.add(entry.id, title)
        self.run.summary["library_entries"] += 1
        return entry.id, False

    def _reconcile_race(self, title: Title, title_id: int) -> tuple[int | None, bool]:
        """The entry the account gained for this title during the import, locked for the row to fill;
        None when there is none, the row is then left out and counted."""
        winner = (
            self.db.query(LibraryEntry).filter_by(user_id=self.run.user_id, title_id=title_id).with_for_update().first()
        )
        if winner is None:
            _log.warning("a same-title race for user_id=%s left no entry to reconcile into", self.run.user_id)
            self._skip("rows lost to a same-title race with no entry to reconcile into")
            return None, False
        self.index.add(winner.id, title)
        return winner.id, True

    def _fill_existing(self, entry: LibraryEntry, item: _LibraryRow) -> bool:
        """Fill what an entry the account already had lacks; True when anything was filled.
        It keeps the date it was added here."""
        row = item.row
        filled = _reconcile_library_entry(entry, row)
        if not entry.url and item.url:
            entry.url = item.url
            filled = True
        pages = renar_import_books.reconcile_book(entry, row, self.dropped)
        edition = self.editions.restore(self.db, entry, row)
        return filled or pages or edition

    def _sync_touched(self) -> None:
        for item_id in self.touched_items:
            item = self.db.get(LibraryEntry, item_id, with_for_update=True)
            if item is not None:
                before = item.status
                _sync_progress(item, self.db)
                if item.status != before:
                    date_latest_status(self.db, item.id, None)  # a status the sync set has no known moment
            self.db.commit()


def import_library(db: Session, rows: list[dict], *, run: ImportRun) -> list[PictureSlot]:
    """Import the rows, and answer the pictures they name. Each existing row is locked (`with_for_update`) and committed
    individually rather than batched into one transaction spanning the whole
    file. Every row already carries a full field snapshot read from this
    same `entry` object just before mutating it, so without a row lock, two
    concurrent reconciles of the same entry (e.g. this import racing the TV
    Time importer, or a second run of this same import) would each read the
    pre-change row, compute their own merge, and whichever commits last
    would silently discard the other's already-committed fields — a lost
    update, not just a "which one wins" tie. Locking serializes the two
    reconciles so the second one reads the first's committed result before
    merging on top of it. Mirrors `tvtime_import.py`'s `_upsert_library_entry`.
    """
    run.report(stage="Importing library", done=0, total=len(rows))
    job = _LibraryImport(db, run)
    job.import_all(rows)
    return job.pictures
