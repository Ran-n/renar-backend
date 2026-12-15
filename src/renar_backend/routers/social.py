#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.566899
Revised: 2026/12/15 10:08:44.835554

Social graph: user search, profiles, follow/unfollow, activity feed.
"""

import logging
from dataclasses import dataclass

from fastapi import APIRouter, Depends, HTTPException, Path, Query, status
from sqlalchemy import BigInteger, case, cast, func, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..catalog.titles import WITH_TITLE_GENRES, escape_like
from ..catalog.watch_corrections import corrections_expr
from ..constants import DEFAULT_EPISODE_RUNTIME, DEFAULT_FILM_RUNTIME
from ..database import constraint_failure, get_db, is_foreign_key_violation, is_unique_violation
from ..models import Follow, LibraryEntry, MediaType, Title, User, UserReport, WatchStatus, prefetch_episode_cache
from ..schemas import PG_INT32_MAX, FeedEntryOut, LibraryEntryOut, PublicUserOut, ReportCreate, redact_for
from ..social.blocks import blocked_pair_ids, hidden_filter, lock_pair
from ..social.errors import TargetGone
from ..social.reports import ReportTarget, add_report, remove_report
from ..users.auth import get_current_user
from ..users.premium import flair
from ._paging import DEFAULT_LIST_LIMIT
from .reviews import reviewer_ids

router = APIRouter(tags=["social"])
_log = logging.getLogger(__name__)
_FOLLOW_CONSTRAINT = "uq_follow_pair"  # models.Follow
# A user id in a path: bounded to what the integer columns store, so an out-of-range id
# is a 422 here and never reaches the advisory lock or a query as a 500.
_USER_ID = Path(ge=1, le=PG_INT32_MAX)


def _user_or_404(user_id: int, db: Session) -> User:
    target = db.get(User, user_id)
    if target is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="User not found")
    return target


def visible_user_or_404(user_id: int, me: User, db: Session) -> User:
    """The user, unless they don't exist or a block stands between them and
    `me` (either direction): both answer the same 404, so a block can't be
    detected by probing. A banned account answers 410 with a neutral notice
    (the same for every banned account, with nothing about it), and it is back
    as soon as it is unbanned."""
    target = _user_or_404(user_id, db)
    if target.banned:
        raise HTTPException(status_code=status.HTTP_410_GONE, detail="This account is suspended")
    if user_id in blocked_pair_ids(db, me.id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="User not found")
    return target


def _is_following(follower_id: int, followed_id: int, db: Session) -> bool:
    return (
        db.query(Follow).filter(Follow.follower_id == follower_id, Follow.followed_id == followed_id).first()
        is not None
    )


def _watch_minutes_expr():
    """Same film/tv-episode minutes formula as stats.get_stats, as a SQL
    expression rather than a per-row Python loop. media_type/runtime_minutes/
    total_episodes live on the shared Title row, not LibraryEntry, hence the
    Title columns instead of LibraryEntry ones."""
    runtime = func.coalesce(Title.runtime_minutes, DEFAULT_FILM_RUNTIME)
    episode_runtime = func.coalesce(Title.runtime_minutes, DEFAULT_EPISODE_RUNTIME)
    episodes = case(
        (
            (LibraryEntry.status == WatchStatus.completed)
            & (LibraryEntry.episodes_watched == 0)
            & Title.total_episodes.isnot(None),
            Title.total_episodes,
        ),
        else_=LibraryEntry.episodes_watched,
    )
    return case(
        (
            (Title.media_type == MediaType.film) & (LibraryEntry.status == WatchStatus.completed),
            runtime,
        ),
        # BIGINT before the product: 100000 episodes x 100000 minutes is past INT32
        (Title.media_type == MediaType.tv_show, cast(episodes, BigInteger) * episode_runtime),
        else_=0,  # a book (or an unfinished film) adds no watch time
    )


def _counts_by(db: Session, column, target_ids: list[int]) -> dict[int, int]:
    """`{user_id: rows}` for the targets that have any, counting rows per
    `column` value."""
    return dict(db.execute(select(column, func.count()).where(column.in_(target_ids)).group_by(column)).all())


def _follow_counts(db: Session, target_ids: list[int], *, group, counted) -> dict[int, int]:
    """Per target, how many follows sit on its `group` side, leaving out the
    banned accounts on the `counted` side (the people counted)."""
    return dict(
        db.execute(
            select(group, func.count())
            .select_from(Follow)
            .join(User, User.id == counted)
            .where(group.in_(target_ids), User.banned.is_(False))
            .group_by(group)
        ).all()
    )


def _watch_minutes_by_user(db: Session, target_ids: list[int]) -> dict[int, int]:
    return dict(
        db.execute(
            # sum() of BIGINT is NUMERIC in Postgres: cast back so the value is an int
            select(
                LibraryEntry.user_id,
                func.coalesce(cast(func.sum(_watch_minutes_expr() + corrections_expr()), BigInteger), 0),
            )
            .select_from(LibraryEntry)
            .join(Title, LibraryEntry.title_id == Title.id)
            .where(LibraryEntry.user_id.in_(target_ids))
            .group_by(LibraryEntry.user_id)
        ).all()
    )


def _viewer_marks(db: Session, me: User, target_ids: list[int]) -> tuple[set[int], set[int]]:
    """The targets `me` follows, and the targets `me` has reported."""
    following_ids = {
        row[0]
        for row in db.execute(
            select(Follow.followed_id).where(Follow.follower_id == me.id, Follow.followed_id.in_(target_ids))
        ).all()
    }
    reported_ids = {
        row[0]
        for row in db.execute(
            select(UserReport.reported_user_id).where(
                UserReport.reporter_id == me.id, UserReport.reported_user_id.in_(target_ids)
            )
        ).all()
    }
    return following_ids, reported_ids


def public_users_batch(targets: list[User], me: User, db: Session) -> list[dict]:
    """All the per-profile counters for a whole list of users in a fixed
    handful of queries, not 5*N: each of followers/following/items/watch-minutes/
    is-following used to be its own scalar subquery *per target user*, so a
    followers/following list with N entries fired 5*N queries."""
    if not targets:
        return []
    target_ids = [t.id for t in targets]
    followers_by_id = _follow_counts(db, target_ids, group=Follow.followed_id, counted=Follow.follower_id)
    following_by_id = _follow_counts(db, target_ids, group=Follow.follower_id, counted=Follow.followed_id)
    items_by_id = _counts_by(db, LibraryEntry.user_id, target_ids)
    watch_minutes_by_id = _watch_minutes_by_user(db, target_ids)
    following_ids, reported_ids = _viewer_marks(db, me, target_ids)
    rev_ids = reviewer_ids(db, target_ids)

    return [
        {
            "id": target.id,
            "username": target.username,
            "avatar": target.avatar,
            **flair(target, rev_ids),
            "created_at": target.created_at,
            "followers": followers_by_id.get(target.id, 0),
            "following": following_by_id.get(target.id, 0),
            "items": items_by_id.get(target.id, 0),
            "total_watch_minutes": int(watch_minutes_by_id.get(target.id, 0)),
            "is_following": target.id in following_ids,
            "is_me": target.id == me.id,
            "reported_by_me": target.id in reported_ids,
        }
        for target in targets
    ]


def _public_user(target: User, me: User, db: Session) -> dict:
    return public_users_batch([target], me, db)[0]


@router.get("/users/search", response_model=list[PublicUserOut])
def search_users(
    q: str = Query(min_length=1, max_length=50),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    query = db.query(User).filter(User.username.ilike(f"%{escape_like(q)}%", escape="\\"), User.id != me.id)
    query = query.filter(hidden_filter(db, me.id, User.id))
    # A stable page: the shortest (closest) names first, then by name.
    users = query.order_by(func.length(User.username), User.username_key, User.id).limit(20).all()
    return public_users_batch(users, me, db)


@router.get("/users/{user_id}", response_model=PublicUserOut)
def get_user(
    user_id: int = _USER_ID,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    return _public_user(visible_user_or_404(user_id, me, db), me, db)


@router.post("/users/{user_id}/follow", status_code=status.HTTP_204_NO_CONTENT)
def follow_user(
    user_id: int = _USER_ID,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    if user_id == me.id:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="You cannot follow yourself")
    lock_pair(db, me.id, user_id)  # a block being made between the two finishes first, then is seen below
    visible_user_or_404(user_id, me, db)
    if not _is_following(me.id, user_id, db):
        db.add(Follow(follower_id=me.id, followed_id=user_id))
        try:
            db.commit()
        except IntegrityError as exc:
            db.rollback()
            if is_foreign_key_violation(exc):  # the followed user was deleted after the check above
                raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="User not found") from exc
            if not is_unique_violation(exc, _FOLLOW_CONSTRAINT):
                _log.error(
                    "following failed on a database constraint that is not a duplicate: %s",
                    constraint_failure(exc),
                )
                raise
            # a concurrent follow request beat us: already following
            _log.info("concurrent follow of user %s by user %s: kept the first", user_id, me.id)


@router.delete("/users/{user_id}/follow", status_code=status.HTTP_204_NO_CONTENT)
def unfollow_user(
    user_id: int = _USER_ID,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    follow = db.query(Follow).filter(Follow.follower_id == me.id, Follow.followed_id == user_id).first()
    if follow:
        db.delete(follow)
        db.commit()


@router.post("/users/{user_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def report_user(
    user_id: int = _USER_ID,
    data: ReportCreate | None = None,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    """Flag a profile (username, avatar, background) for the moderators."""
    if user_id == me.id:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="You can't report yourself")
    visible_user_or_404(user_id, me, db)
    reason = data.reason if data else ""
    target = ReportTarget(UserReport, UserReport.reported_user_id, user_id, UserReport.reporter_id, "uq_user_report")
    try:
        add_report(db, target, me.id, reason=reason)
    except TargetGone:  # the account was deleted between the check above and the write
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None


@router.delete("/users/{user_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def unreport_user(
    user_id: int = _USER_ID,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    remove_report(
        db,
        ReportTarget(UserReport, UserReport.reported_user_id, user_id, UserReport.reporter_id, "uq_user_report"),
        me.id,
    )


@dataclass(frozen=True)
class _FollowSide:
    """One direction of the follow graph. `owned` names the Follow column
    holding the list's owner; `shown` names the column holding the people
    listed."""

    owned: str
    shown: str


_FOLLOWING = _FollowSide(owned="follower_id", shown="followed_id")
_FOLLOWERS = _FollowSide(owned="followed_id", shown="follower_id")


@dataclass(frozen=True)
class _FollowQuery:
    side: _FollowSide
    limit: int | None
    offset: int


def _following_query(
    limit: int | None = Query(default=None, ge=1, le=500),
    offset: int = Query(default=0, ge=0),
) -> _FollowQuery:
    return _FollowQuery(_FOLLOWING, limit, offset)


def _follow_list(db: Session, me: User, user_id: int, *, query: _FollowQuery) -> list[dict]:
    """One page of the users on one side of ``user_id``'s follows, newest
    follow first. Users blocked either way with ``me`` are left out."""
    visible_user_or_404(user_id, me, db)
    limit = DEFAULT_LIST_LIMIT if query.limit is None else query.limit
    shown_column = getattr(Follow, query.side.shown)
    statement = db.query(Follow).filter(getattr(Follow, query.side.owned) == user_id)
    statement = statement.filter(hidden_filter(db, me.id, shown_column))
    follows = statement.order_by(Follow.created_at.desc(), Follow.id.desc()).offset(query.offset).limit(limit).all()
    shown_ids = [getattr(follow, query.side.shown) for follow in follows]
    users_by_id = _users_by_id(db, shown_ids)
    # an account deleted since its follow row was read is left out, not a KeyError
    return public_users_batch([users_by_id[sid] for sid in shown_ids if sid in users_by_id], me, db)


def _users_by_id(db: Session, user_ids: list[int]) -> dict[int, User]:
    return {u.id: u for u in db.query(User).filter(User.id.in_(user_ids))}


@router.get("/users/{user_id}/following", response_model=list[PublicUserOut])
def list_following(
    user_id: int = _USER_ID,
    query: _FollowQuery = Depends(_following_query),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    return _follow_list(db, me, user_id, query=query)


def _followers_query(
    limit: int | None = Query(default=None, ge=1, le=500),
    offset: int = Query(default=0, ge=0),
) -> _FollowQuery:
    return _FollowQuery(_FOLLOWERS, limit, offset)


@router.get("/users/{user_id}/followers", response_model=list[PublicUserOut])
def list_followers(
    user_id: int = _USER_ID,
    query: _FollowQuery = Depends(_followers_query),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    return _follow_list(db, me, user_id, query=query)


USER_MEDIA_PAGE_SIZE = 100
FEED_PAGE_SIZE = 50


@router.get("/users/{user_id}/media", response_model=list[LibraryEntryOut])
def user_media(
    user_id: int = _USER_ID,
    offset: int = Query(default=0, ge=0),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    visible_user_or_404(user_id, me, db)
    entries = (
        db.query(LibraryEntry)
        .options(*WITH_TITLE_GENRES)
        .filter(LibraryEntry.user_id == user_id)
        .order_by(LibraryEntry.updated_at.desc(), LibraryEntry.id.desc())
        .offset(offset)
        .limit(USER_MEDIA_PAGE_SIZE)
        .all()
    )
    prefetch_episode_cache(db, (e.title_id for e in entries))
    return [redact_for(me.id, e) for e in entries]


@router.get("/feed", response_model=list[FeedEntryOut])
def activity_feed(
    offset: int = Query(default=0, ge=0),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    # A subquery, not a list: following thousands of accounts loads none of them.
    followed = select(Follow.followed_id).where(Follow.follower_id == me.id)
    query = (
        db.query(LibraryEntry, User)
        .join(User, LibraryEntry.user_id == User.id)
        .options(*WITH_TITLE_GENRES)
        .filter(LibraryEntry.user_id.in_(followed))
    )
    query = query.filter(hidden_filter(db, me.id, LibraryEntry.user_id))
    entries = (
        query.order_by(LibraryEntry.updated_at.desc(), LibraryEntry.id.desc())
        .offset(offset)
        .limit(FEED_PAGE_SIZE)
        .all()
    )
    rev_ids = reviewer_ids(db, {owner.id for _, owner in entries})
    return [
        {
            "user_id": item.user_id,
            "username": owner.username,
            **flair(owner, rev_ids),
            "item_id": item.id,
            "media_type": item.media_type.value,
            "title": item.title,
            "year": item.year,
            "poster_url": item.poster_url,
            "status": item.status.value,
            "rating": item.rating,
            "title_id": item.title_id,
            "episodes_watched": item.episodes_watched,
            "total_episodes": item.total_episodes,
            "pages_read": item.pages_read,
            "page_count": item.pages_total,
            "updated_at": item.updated_at,
        }
        for item, owner in entries
    ]
