#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 00:48:13.743451
Revised: 2026/12/26 01:09:51.484878

What an import may do to a title other accounts use.

A title without a supplier number is shared by its name, so an entry of the
importing account can sit on the title everybody with that name uses. A file
that gives the name another series' number must not turn everybody's title into
that series. So a file numbers a title (catalog/titles.py's backfills, which may
merge it into the title that holds the number) only while nobody but the
importing account has anything on it; otherwise only that account's own things
move to the numbered title (catalog/title_merge.py ``move_own_rows``) and the
shared title stays as it is. The server's own daily match
(social/notifier.py ``retry_unmatched_titles``) still numbers a shared title for
everybody.
"""

import logging
from dataclasses import replace

from sqlalchemy import inspect, select
from sqlalchemy.orm import Session, aliased

from ..models import Comment, LibraryEntry, List, ListItem, Review, Title
from .title_merge import move_own_rows
from .titles import (
    TitleFill,
    TitleSpec,
    backfill_title_tmdb_id,
    backfill_title_tvdb_id,
    find_or_create_title,
    find_title,
    lock_for_reference,
)

_log = logging.getLogger(__name__)


def _others_in_threads(title_id: int, user_id: int):
    """The comments of the title's threads, replies included, that aren't ``user_id``'s. A deleted
    account's placeholder is nobody's, so it counts as somebody else's."""
    thread = select(Comment.id, Comment.user_id).where(Comment.title_id == title_id).cte(name="threads", recursive=True)
    reply = aliased(Comment)
    thread = thread.union_all(select(reply.id, reply.user_id).where(reply.parent_id == thread.c.id))
    return select(thread.c.id).where(thread.c.user_id.is_distinct_from(user_id))


def used_by_others(db: Session, title: Title, user_id: int) -> bool:
    """Whether an account other than ``user_id`` has an entry, a comment, a review or a list item on ``title``."""
    uses = (
        select(LibraryEntry.id).where(LibraryEntry.title_id == title.id, LibraryEntry.user_id != user_id),
        select(Review.id).where(Review.title_id == title.id, Review.user_id != user_id),
        select(ListItem.id).join(List).where(ListItem.title_id == title.id, List.user_id != user_id),
        _others_in_threads(title.id, user_id),
    )
    return any(db.scalar(use.limit(1)) is not None for use in uses)


def _lacks(title: Title, spec: TitleSpec) -> bool:
    """Whether the backfills would give ``title`` the number of ``spec``: a TMDB id where it has none,
    a TVDB id where it has neither."""
    if spec.tmdb_id is not None:
        return title.tmdb_id is None
    return spec.tvdb_id is not None and title.tmdb_id is None and title.tvdb_id is None


def _number(db: Session, title: Title, spec: TitleSpec) -> Title:
    fill = TitleFill(spec.title, spec.poster_url, spec.runtime_minutes, spec.total_episodes)
    if spec.tmdb_id is not None:
        backfill_title_tmdb_id(db, title, spec.tmdb_id, fill=fill)
    else:
        backfill_title_tvdb_id(db, title, spec.tvdb_id, fill=fill)
    # the number may have been another title's: ``title`` was merged into that one
    return find_title(db, spec) if inspect(title).deleted else title


def numbered_for_importer(db: Session, title: Title, spec: TitleSpec, *, user_id: int) -> Title:
    """The title ``user_id``'s things on ``title`` belong to once a file says it is ``spec``'s number:
    ``title`` itself, numbered or as it was, or the title that holds the number. No commit."""
    if not _lacks(title, spec):
        return title
    lock_for_reference(db, title)  # somebody adding it right now is seen by the check below
    db.refresh(title)  # and so is a number it was given meanwhile
    if not used_by_others(db, title, user_id):
        return _number(db, title, spec)
    # one number only: a TVDB id beside the TMDB one may be the shared title's own
    number = replace(spec, tvdb_id=None) if spec.tmdb_id is not None else spec
    target = find_or_create_title(db, number)
    move_own_rows(db, user_id, source=title, target=target)
    _log.info("import of user_id=%s: title_id=%s is shared, so only their things moved", user_id, title.id)
    return target


def spec_for_importer(db: Session, spec: TitleSpec, user_id: int) -> TitleSpec:
    """``spec`` without its TVDB id when that is the only number of a title others use: with both
    ids, find_or_create_title would give that title the TMDB id, which came with the file's row."""
    if spec.tmdb_id is None or spec.tvdb_id is None:
        return spec
    held = lock_for_reference(db, find_title(db, TitleSpec(spec.media_type, tvdb_id=spec.tvdb_id)))
    shared = held is not None and held.tmdb_id is None and used_by_others(db, held, user_id)
    return replace(spec, tvdb_id=None) if shared else spec
