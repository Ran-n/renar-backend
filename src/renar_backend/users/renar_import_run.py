#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.556367
Revised: 2026/12/14 17:45:19.742316

What one Renar-export import run shares between its stages: the account,
the summary it reports, the progress reporter, the rewatches it may still
add and the titles it has already refreshed from TMDB. Also the one way a
run gets a shared catalog title (screen_title), so every stage refreshes a
title once per run instead of once per row that names it.
"""

from collections.abc import Callable
from dataclasses import dataclass, field

from sqlalchemy.orm import Session

from ..catalog.titles import TitleSpec, find_or_create_title
from ..models import Title, User
from ..tmdb.tmdb_store import refresh_title_details
from .import_limits import ImportRefusedError


def require_account(db: Session, user_id: int) -> None:
    """Refuses the run when its account was deleted while it ran (a write for
    a missing account fails on its foreign key)."""
    if db.query(User.id).filter(User.id == user_id).first() is None:
        raise ImportRefusedError("This account no longer exists.")


@dataclass
class ImportRun:
    """One import run's shared state. ``report`` takes progress as keyword
    fields (stage, done, total) for the status poll."""

    user_id: int
    summary: dict
    report: Callable[..., None]
    rewatches_left: int
    refreshed_titles: set[int] = field(default_factory=set)


def screen_title(db: Session, spec: TitleSpec, run: ImportRun) -> Title:
    """A film's or series' shared Title, found or created, and filled from TMDB
    (refresh_title_details) the first time this run names it. Later rows of the
    same run that name it find it already filled."""
    title = find_or_create_title(db, spec)
    if title.id not in run.refreshed_titles:
        run.refreshed_titles.add(title.id)
        refresh_title_details(db, title)
    return title
