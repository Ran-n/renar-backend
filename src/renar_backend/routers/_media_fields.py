#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:29:26.753822
Revised: 2026/12/14 18:47:02.804872

Which library-entry fields belong to which media type, and the derived
changes a book's progress makes (item 72). Shared by POST /media and
PATCH /media/{id} so both refuse the same wrong-type fields the same way.
"""

import logging

from fastapi import HTTPException, status

from ..models import LibraryEntry, MediaType, WatchStatus

_log = logging.getLogger(__name__)

_TV_PROGRESS = frozenset({"episodes_watched", "current_season", "current_episode"})
_BOOK_PROGRESS = frozenset({"pages_read", "edition_pages"})
_BOOK_FACTS = frozenset({"page_count", "authors", "edition_id", "isbn"})
# A field set on an entry of another type is refused with 422: a show's
# episode progress, and a book's pages, facts and editions.
_TYPE_ONLY_FIELDS: dict[str, frozenset[MediaType]] = {
    **dict.fromkeys(_TV_PROGRESS, frozenset({MediaType.tv_show})),
    **dict.fromkeys(_BOOK_PROGRESS | _BOOK_FACTS, frozenset({MediaType.book})),
}
# Every type's word in the refusal: "... not applicable to a <word>".
_TYPE_WORDS = {MediaType.film: "film", MediaType.tv_show: "TV show", MediaType.book: "book"}
# The fields whose change is the user saying "I got further": they move
# last_watched_at like a watch does.
PROGRESS_FIELDS = _TV_PROGRESS | {"pages_read"}


def refuse_wrong_type_fields(media_type: MediaType, fields: set[str], *, entry_id: int | None = None) -> None:
    """422 when ``fields`` holds one that belongs to another media type."""
    wrong = sorted(f for f in fields if f in _TYPE_ONLY_FIELDS and media_type not in _TYPE_ONLY_FIELDS[f])
    if not wrong:
        return
    word = _TYPE_WORDS[media_type]
    _log.info("refused %s on a %s (entry %s)", ", ".join(wrong), word, entry_id)
    raise HTTPException(
        status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
        detail=f"{', '.join(wrong)} not applicable to a {word}",
    )


def book_status_after(old_status: WatchStatus, changed: dict) -> WatchStatus | None:
    """The status a book's page progress moves it to: reading a page of a
    Planned book starts it, as marking a first episode starts a show. None
    when the progress changes no status (or the caller sets one itself)."""
    if "status" in changed or not changed.get("pages_read"):
        return None
    return WatchStatus.watching if old_status == WatchStatus.want_to_watch else None


def fill_finished_pages(item: LibraryEntry) -> None:
    """A book marked finished has read its whole known length, so stats and
    the progress bar agree with "Read"; more pages than that stay as they are."""
    total = item.pages_total
    if item.status == WatchStatus.completed and total and item.pages_read < total:
        _log.info("entry %s finished: pages_read %s -> %s", item.id, item.pages_read, total)
        item.pages_read = total


# Types watched (or read) as a whole, never by episode: their first watch is
# one whole-item watch event, set by a status change.
WHOLE_ITEM_TYPES = frozenset({MediaType.film, MediaType.book})


def derive_book_status(media_type: MediaType, old_status: WatchStatus, changed: dict) -> None:
    """Add to ``changed`` the status a book's page progress implies (see book_status_after)."""
    if media_type != MediaType.book:
        return
    new_status = book_status_after(old_status, changed)
    if new_status is not None:
        _log.info("book progress moved status %s -> %s", old_status.value, new_status.value)
        changed["status"] = new_status


def moves_last_watched(item: LibraryEntry, changed: dict, old_status: WatchStatus) -> bool:
    """Whether a PATCH is the user saying they watched, started or read further: a status
    changed to watching or completed, or a progress field whose value changes. The status the
    entry already has, sent again, is no new watch, and neither is a progress value the entry
    already has (a client resending its whole form). A finished book stays finished without a
    new date: its diary date is the day it was finished, so a page edit (or completed set again)
    doesn't move it. Call it before the changed fields are written: it compares against the entry."""
    if item.media_type == MediaType.book and old_status == item.status == WatchStatus.completed:
        return False
    status = changed.get("status")
    if status in (WatchStatus.watching, WatchStatus.completed) and status != old_status:
        return True
    return any(getattr(item, field) != value for field, value in changed.items() if field in PROGRESS_FIELDS)
