#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.783988
Revised: 2026/12/23 13:25:45.174957

The books' background tasks (items 75-76), each enabled and scheduled on
its own like the others (task_runs.py, the admin Periodic Tasks page):

- ``adaptations_refresh``: book <-> screen links 30 days old are asked of
  Wikidata again (wikidata/adaptations.py).
- ``book_edition_guess``: books added while Open Library was down get the
  edition a Renar import named for them, or the guess they missed, in their
  reader's language (200 a run; a run
  stops at the first Open Library failure and the rest wait a day).

Each run opens its own session and records its outcome; a failing run is
logged with its traceback and recorded as an error, and the loop goes on.
"""

import asyncio
import logging
from collections.abc import Callable

from sqlalchemy import select
from sqlalchemy.orm import Session, selectinload

from . import task_runs
from .database import SessionLocal
from .models import LibraryEntry, MediaType, Title, User, utcnow
from .openlibrary.openlibrary_http import OpenLibraryUnavailable
from .routers._book_editions import guess_for
from .users.renar_import_books import give_wanted_edition
from .wikidata import adaptations

_log = logging.getLogger(__name__)

_BOOT_DELAY_SECONDS = 15  # let the app finish booting, as the other loops do
EDITION_GUESSES_PER_RUN = 200


def _edition_for(db: Session, item: LibraryEntry, language: str | None) -> bool:
    """Give ``item`` the edition an import left waiting, else a guess; False
    (nothing set) while Open Library is down."""
    try:
        if item.wanted_edition_id is not None and give_wanted_edition(db, item):
            return True
    except OpenLibraryUnavailable:
        _log.warning("Open Library unavailable: an imported edition still waits")
        return False
    return guess_for(db, item, language)


def guess_missing_editions(db: Session) -> int:
    """Guess the edition of book entries that never had one tried (oldest
    first); the number guessed. Stops while Open Library is down."""
    rows = db.execute(
        select(LibraryEntry, User.language)
        .join(Title, LibraryEntry.title_id == Title.id)
        .join(User, LibraryEntry.user_id == User.id)
        .options(selectinload(LibraryEntry.title_ref))
        .where(
            Title.media_type == MediaType.book,
            Title.openlibrary_work_id.is_not(None),
            LibraryEntry.edition_id.is_(None),
            LibraryEntry.edition_source.is_(None),
        )
        .order_by(LibraryEntry.id)
        .limit(EDITION_GUESSES_PER_RUN)
    ).all()
    done = 0
    for item, language in rows:
        if not _edition_for(db, item, language):
            break
        db.commit()
        done += 1
    return done


def _once(work: Callable) -> int:
    with SessionLocal() as db:
        return work(db)


async def _task_loop(task_key: str, work: Callable, what: str) -> None:
    """Run ``work(db)`` every interval of ``task_key`` while it is enabled;
    ``what`` names the count it returns in the recorded detail."""
    await asyncio.sleep(_BOOT_DELAY_SECONDS)
    while True:
        if not await asyncio.to_thread(task_runs.is_enabled, task_key):
            _log.info("%s skipped: disabled", task_key)
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(_once, work)
                _log.info("%s done: %d %s", task_key, n, what)
                await asyncio.to_thread(task_runs.record_run, task_key, started, "ok", detail=f"{n} {what}")
            except Exception:
                _log.exception("%s failed", task_key)
                await asyncio.to_thread(
                    task_runs.record_run, task_key, started, "error", detail="run failed, see server logs"
                )
        await asyncio.sleep(await asyncio.to_thread(task_runs.get_interval_minutes, task_key) * 60)


def start_book_tasks() -> list[asyncio.Task]:
    """Launch the books' task loops."""
    return [
        asyncio.create_task(_task_loop("adaptations_refresh", adaptations.refresh_oldest, "titles refreshed")),
        asyncio.create_task(_task_loop("book_edition_guess", guess_missing_editions, "editions guessed")),
    ]
