#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.875365
Revised: 2026/12/23 12:39:47.749604

Comments on titles (global across users), with likes, nested replies and
user reports.
"""

import logging
from dataclasses import dataclass
from typing import Annotated, Literal

from fastapi import APIRouter, Depends, HTTPException, Query, status
from sqlalchemy import or_
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..constants import MAX_REPLY_DEPTH
from ..database import constraint_failure, get_db, is_foreign_key_violation
from ..events import publish as publish_event
from ..models import (
    Comment,
    CommentLike,
    CommentReport,
    EpisodeWatch,
    LibraryEntry,
    MediaType,
    Title,
    User,
    WatchStatus,
)
from ..schemas import PG_INT32_MAX, CommentCreate, CommentOut, ReportCreate
from ..schemas.common import MAX_EPISODE_NUMBER, MAX_SEASON_NUMBER
from ..social.blocks import hidden_among, hidden_filter, is_hidden
from ..social.comment_placeholders import prune_placeholders
from ..social.comment_threads import ancestor_depth, load_thread, resolve_root_scope
from ..social.errors import TargetGone
from ..social.reactions import DISLIKE, LIKE, ReactionTarget, clear_reaction, reaction_counts, set_reaction
from ..social.reports import ReportTarget, add_report, remove_report
from ..users.auth import get_current_user
from ..users.premium import flair
from .reviews import reviewer_ids
from .title_query import find_named_title, find_or_create_named_title

router = APIRouter(prefix="/comments", tags=["comments"])
_log = logging.getLogger(__name__)


THREAD_PAGE_SIZE = 100  # top-level comments a page; their replies come along


@dataclass(frozen=True)
class _ThreadScope:
    """The title and the episode a thread is about. Watch and rating facts
    are read for this (season, episode) pair."""

    title_id: int
    season: int | None
    episode: int | None


def _build_watch_info(db: Session, user_ids: set[int], scope: _ThreadScope) -> dict[int, tuple[bool, int | None]]:
    """`{user_id: (seen, rating)}` for every commenter in a thread, off each
    commenter's own library entry for this title — every comment in a
    `list_comments`/`create_comment` call shares the same (season, episode)
    scope (replies inherit their root's, and root comments are only ever
    fetched filtered to one season/episode pair), so this is computed once
    per request rather than per comment. `rating` is the commenter's own
    1-100 grade (EpisodeWatch.rating for an episode-scoped thread,
    LibraryEntry.rating for a title-level one) — never another user's rating
    merged in, and never TMDB's. A commenter with no library entry for this
    title at all is simply absent, so callers default to (False, None).
    `seen` is "the commenter has watched it", read the way anyone can read it:
    for an episode thread, that episode's watch row; for a title-level thread,
    the entry's public status (watching or completed, as GET /users/{id}/media
    shows it to every viewer). last_watched_at is owner-only, so it is not used."""
    entries = (
        db.query(LibraryEntry).filter(LibraryEntry.user_id.in_(user_ids), LibraryEntry.title_id == scope.title_id).all()
    )
    if not entries:
        return {}
    if scope.episode is not None:
        entry_by_id = {e.id: e for e in entries}
        watches = (
            db.query(EpisodeWatch)
            .filter(
                EpisodeWatch.media_item_id.in_(entry_by_id.keys()),
                EpisodeWatch.season == scope.season,
                EpisodeWatch.episode == scope.episode,
            )
            .all()
        )
        watch_by_entry_id = {w.media_item_id: w for w in watches}
        return {
            e.user_id: (
                e.id in watch_by_entry_id,
                watch_by_entry_id[e.id].rating if e.id in watch_by_entry_id else None,
            )
            for e in entries
        }
    started = (WatchStatus.watching, WatchStatus.completed)
    return {e.user_id: (e.status in started, e.rating) for e in entries}


@dataclass(frozen=True)
class _ThreadView:
    """What rendering a thread needs besides each comment: the viewer, the
    reply tree, the commenters' watch facts and which of them are reviewers."""

    me: User
    children_by_parent: dict[int | None, list[Comment]]
    watch_info: dict[int, tuple[bool, int | None]] | None
    reviewer_id_set: set[int] | None


# What a placeholder (social/comment_placeholders.py) answers where a comment has its author's name, looks and marks.
_NO_AUTHOR = {"username": None, "avatar": None}


def _author_fields(author: User | None, reviewer_id_set: set[int] | None) -> dict:
    if author is None:
        return _NO_AUTHOR
    return {"username": author.username, "avatar": author.avatar, **flair(author, reviewer_id_set or ())}


def _comment_out(c: Comment, view: _ThreadView, depth: int = 0) -> dict:
    replies = view.children_by_parent.get(c.id, [])
    seen, author_rating = (view.watch_info or {}).get(c.user_id, (False, None))
    return {
        "id": c.id,
        "user_id": c.user_id,
        "parent_id": c.parent_id,
        **_author_fields(c.author, view.reviewer_id_set),
        "text": c.text,
        "created_at": c.created_at,
        **reaction_counts(c.likes, view.me.id),
        "mine": c.user_id == view.me.id,
        "reported_by_me": any(r.user_id == view.me.id for r in c.reports),
        "seen_by_author": seen,
        "author_rating": author_rating,
        "replies": [_comment_out(r, view, depth + 1) for r in replies] if depth < MAX_REPLY_DEPTH else [],
    }


def _without_authors(
    children_by_parent: dict[int | None, list[Comment]], author_ids: set[int]
) -> dict[int | None, list[Comment]]:
    """The reply lists minus every reply written by one of `author_ids`.
    The tree is rendered by walking these lists down from the roots, so a
    dropped reply takes its whole subtree with it: a reply makes no sense
    without the comment it answers."""
    return {
        parent_id: [c for c in children if c.user_id not in author_ids]
        for parent_id, children in children_by_parent.items()
    }


_ROOT_ORDER = {
    "desc": (Comment.created_at.desc(), Comment.id.desc()),
    "asc": (Comment.created_at.asc(), Comment.id.asc()),
}


@dataclass(frozen=True)
class ThreadQuery:
    """The query string of GET /comments: which thread, and which page of it.
    A dataclass so the endpoint takes one parameter object, not seven."""

    title_id: Annotated[int | None, Query(ge=1, le=PG_INT32_MAX)] = None  # a catalog title, by its Renar id
    media_type: MediaType | None = None  # with title: a title the catalog doesn't know
    title: Annotated[str | None, Query(max_length=300)] = None
    season: Annotated[int | None, Query(ge=0, le=MAX_SEASON_NUMBER)] = None
    episode: Annotated[int | None, Query(ge=0, le=MAX_EPISODE_NUMBER)] = None
    sort: Literal["asc", "desc"] = "desc"
    offset: Annotated[int, Query(ge=0)] = 0


def _check_thread_scope(q: ThreadQuery, media_type: MediaType | None) -> None:
    """Refuse a thread that names no thread, as POST /comments does: season and
    episode come together, and only a show has them (a film or book has none)."""
    if (q.season is None) != (q.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="season and episode must be given together",
        )
    if media_type not in (None, MediaType.tv_show) and q.season is not None:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="a film or book thread has no season or episode",
        )


def _root_page(db: Session, title_id: int, q: ThreadQuery, *, me_id: int) -> list[int]:
    """The ids of one page of top-level comments, in ``q.sort`` order. Authors
    hidden from ``me_id`` (see hidden_filter) are filtered in SQL so the page
    limit counts visible comments only. A placeholder has no author to hide,
    and NOT IN would drop its NULL."""
    roots = db.query(Comment.id).filter(
        Comment.title_id == title_id,
        Comment.season == q.season,
        Comment.episode == q.episode,
        Comment.parent_id.is_(None),  # replies come nested under their parent
        or_(Comment.user_id.is_(None), hidden_filter(db, me_id, Comment.user_id)),
    )
    # id breaks ties between comments stamped in the same instant, so the
    # two directions are exact mirrors of each other
    ordered = roots.order_by(*_ROOT_ORDER[q.sort]).offset(q.offset).limit(THREAD_PAGE_SIZE)
    return [cid for (cid,) in ordered.all()]


@router.get("", response_model=list[CommentOut])
def list_comments(q: ThreadQuery = Depends(), db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    """Top-level comments of one thread, replies nested under their parent,
    THREAD_PAGE_SIZE roots a page from `offset` (older pages past the first).

    `sort` orders the top-level comments by posting time: "desc" (default)
    is newest first, "asc" is oldest first (chronological). Replies always
    read oldest first under their parent, whatever `sort` says: a
    conversation only makes sense in the order it was written.
    """
    _check_thread_scope(q, q.media_type)
    target = find_named_title(db, q)
    if target is None:  # nobody has tracked or commented on this title yet
        return []
    _check_thread_scope(q, target.media_type)
    root_ids = _root_page(db, target.id, q, me_id=me.id)
    if not root_ids:
        return []
    by_id, children_by_parent = load_thread(db, root_ids)
    author_ids = {c.user_id for c in by_id.values()} - {None}
    if hidden_authors := hidden_among(db, me.id, author_ids):
        children_by_parent = _without_authors(children_by_parent, hidden_authors)
    watch_info = _build_watch_info(db, author_ids, _ThreadScope(target.id, q.season, q.episode))
    view = _ThreadView(me, children_by_parent, watch_info, reviewer_ids(db, author_ids))
    # a root deleted between the page read and the thread load is left out, not a KeyError
    return [_comment_out(by_id[cid], view) for cid in root_ids if cid in by_id]


def _check_reply_parent(db: Session, me: User, data: CommentCreate, *, target: Title) -> None:
    """Refuse a reply whose parent is missing, blocked, outside this thread,
    or already at the nesting limit."""
    # Locked (FOR KEY SHARE) until the commit: a delete of the parent waits for this reply.
    parent = db.query(Comment).filter(Comment.id == data.parent_id).with_for_update(read=True, key_share=True).first()
    # A blocked pair can't reply to each other; same answer as a comment
    # that doesn't exist, so a block can't be detected by probing. A
    # placeholder says nothing to reply to.
    if parent is None or parent.user_id is None or is_hidden(db, me.id, parent.user_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Parent comment not found")
    root_title_id, root_season, root_episode = resolve_root_scope(db, parent)
    if root_title_id != target.id or root_season != data.season or root_episode != data.episode:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Parent comment is not in this thread",
        )
    if ancestor_depth(db, parent) + 1 >= MAX_REPLY_DEPTH:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Reply nesting limit reached",
        )


def _parent_exists(db: Session, parent_id: int) -> bool:
    return db.query(Comment.id).filter(Comment.id == parent_id).first() is not None


def _commit_comment(db: Session, parent_id: int | None) -> None:
    """Commit a new comment. When the reply's parent was deleted after the check (the lock in
    _check_reply_parent makes that rare; this is the backstop), the answer is 404. Any other
    constraint failure is logged by name and re-raised."""
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if parent_id is not None and is_foreign_key_violation(exc) and not _parent_exists(db, parent_id):
            raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Parent comment not found") from None
        _log.error("creating a comment failed on a constraint: %s", constraint_failure(exc))
        raise


@router.post("", status_code=status.HTTP_201_CREATED, response_model=CommentOut)
def create_comment(
    data: CommentCreate,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    # a title named only by its id must already exist; one given with its name is found or created
    target = find_or_create_named_title(db, data)
    if data.parent_id is not None:
        _check_reply_parent(db, me, data, target=target)
    comment = Comment(
        user_id=me.id,
        # Only root comments (parent_id is None) store scope directly; a
        # reply's scope is derived from its thread root (comment_threads.py)
        # instead of being copied onto every row.
        title_id=target.id if data.parent_id is None else None,
        parent_id=data.parent_id,
        season=data.season if data.parent_id is None else None,
        episode=data.episode if data.parent_id is None else None,
        text=data.text,
    )
    db.add(comment)
    _commit_comment(db, data.parent_id)
    db.refresh(comment)
    publish_event(me.id, "comment_changed")
    # `data.season`/`data.episode` are the thread's real scope even for a
    # reply (the Comment row itself stores None there — see above — but the
    # request payload is validated against the parent's own root scope just
    # above, so it's already the right pair to look up watch/rating info by).
    scope = _ThreadScope(target.id, data.season, data.episode)
    watch_info = _build_watch_info(db, {comment.user_id}, scope)
    rev_ids = reviewer_ids(db, {comment.user_id})
    return _comment_out(comment, _ThreadView(me, {}, watch_info, rev_ids))


@router.delete("/{comment_id}", status_code=status.HTTP_204_NO_CONTENT)
def delete_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    comment = db.get(Comment, comment_id)
    if comment is None or comment.user_id != me.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    parent_id = comment.parent_id
    db.delete(comment)
    db.flush()
    prune_placeholders(db, [parent_id])  # the last reply under a deleted account's comment takes it along
    db.commit()
    publish_event(me.id, "comment_changed")


def _reachable_or_404(db: Session, comment_id: int, me: User) -> Comment:
    """A comment the caller may react to or report. One hidden by a block, or
    a placeholder (nobody's any more), answers like a missing one."""
    comment = db.get(Comment, comment_id)
    if comment is None or comment.user_id is None or is_hidden(db, me.id, comment.user_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return comment


def _set_reaction(db: Session, comment_id: int, me: User, *, value: int) -> None:
    """Set the caller's reaction (see social/reactions.py) on a comment that
    must be reachable, and tell the caller's other sessions when it changed."""
    _reachable_or_404(db, comment_id, me)
    target = ReactionTarget(CommentLike, CommentLike.comment_id, comment_id, "uq_comment_like")
    try:
        changed = set_reaction(db, target, me.id, value=value)
    except TargetGone:  # the comment was deleted between the check above and the write
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None
    if changed:
        publish_event(me.id, "comment_changed")


def _clear_reaction(db: Session, comment_id: int, me: User, *, value: int) -> None:
    target = ReactionTarget(CommentLike, CommentLike.comment_id, comment_id, "uq_comment_like")
    if clear_reaction(db, target, me.id, value=value):
        publish_event(me.id, "comment_changed")


@router.post("/{comment_id}/like", status_code=status.HTTP_204_NO_CONTENT)
def like_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _set_reaction(db, comment_id, me, value=LIKE)


@router.delete("/{comment_id}/like", status_code=status.HTTP_204_NO_CONTENT)
def unlike_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _clear_reaction(db, comment_id, me, value=LIKE)


@router.post("/{comment_id}/dislike", status_code=status.HTTP_204_NO_CONTENT)
def dislike_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _set_reaction(db, comment_id, me, value=DISLIKE)


@router.delete("/{comment_id}/dislike", status_code=status.HTTP_204_NO_CONTENT)
def undislike_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _clear_reaction(db, comment_id, me, value=DISLIKE)


@router.post("/{comment_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def report_comment(
    comment_id: int,
    data: ReportCreate | None = None,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    comment = _reachable_or_404(db, comment_id, me)
    if comment.user_id == me.id:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="You can't report your own comment")
    target = ReportTarget(
        CommentReport, CommentReport.comment_id, comment_id, CommentReport.user_id, "uq_comment_report"
    )
    try:
        add_report(db, target, me.id, reason=data.reason if data else "")
    except TargetGone:  # the comment was deleted between the check above and the write
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None


@router.delete("/{comment_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def unreport_comment(
    comment_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    remove_report(
        db,
        ReportTarget(CommentReport, CommentReport.comment_id, comment_id, CommentReport.user_id, "uq_comment_report"),
        me.id,
    )
