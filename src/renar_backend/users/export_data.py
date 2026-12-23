#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:06.965957
Revised: 2026/12/23 21:17:49.721295

What goes into a personal-data export (users/export.py), one function per
file in the archive (the library is in export_library.py): everything the account's owner gave Renar or made by
using it. Left out: secrets (password hash, confirmation codes), reports and
blocks others made about the account, and the moderation and abuse records,
which the privacy policy covers separately.

Deliberately not reusing the *_out Pydantic schemas: those shape API
responses for the frontend (expand params, computed URLs, etc.) and would
silently drop or reshape fields as that surface evolves. An export's job is
to be complete and stable, not to track the API — so it reads the ORM rows
directly and lists every field explicitly.
"""

from datetime import UTC, datetime

from sqlalchemy.orm import Session, joinedload, selectinload

from ..badge_models import UserBadge, UserStreak
from ..models import (
    Comment,
    CommentLike,
    CommentReport,
    EndpointStat,
    Follow,
    List,
    ListItem,
    LoginEvent,
    Notification,
    RequestDay,
    Review,
    ReviewLike,
    ReviewReport,
    Title,
    User,
    UserBlock,
    UserReport,
)
from ..social.comment_threads import Scope, root_scopes
from .export_format import image_ref, iso, title_ref


def profile(user: User) -> dict:
    return {
        "username": user.username,
        "email": user.email,
        "email_confirmed": user.email_confirmed,
        "pending_email": user.pending_email,
        "language": user.language,
        "show_original_titles": user.show_original_titles,
        "theme": user.theme,
        "home_hero_enabled": user.home_hero_enabled,
        "home_on_launch": user.home_on_launch,
        "home_progress_style": user.home_progress_style,
        "home_season_color": user.home_season_color,
        "home_series_color": user.home_series_color,
        "countdown_colors": user.countdown_colors,
        "status_colors": user.status_colors,
        "episode_label_style": user.episode_label_style,
        "ring_color": user.ring_color,
        "name_color": user.name_color,
        "avatar": image_ref(user.avatar_image),
        "background": image_ref(user.background_image),
        "is_premium": user.is_premium,
        "premium_until": iso(user.premium_until),
        "tester_since": iso(user.tester_since),
        "verified": user.verified,
        "verification_requested": user.verification_requested,
        "total_watch_minutes": user.total_watch_minutes,
        "terms_accepted_at": iso(user.terms_accepted_at),
        "password_changed_at": iso(user.password_changed_at),
        "deletion_requested_at": iso(user.deletion_requested_at),
        "created_at": iso(user.created_at),
        "last_active_at": iso(user.last_active_at),
        "exported_at": iso(datetime.now(UTC)),
    }


def _comment(comment: Comment, scope: Scope, titles: dict[int, Title]) -> dict:
    title_id, season, episode = scope
    return {
        # `id`/`parent_id` are this instance's own row ids, not portable
        # identifiers — kept so the reader in users/renar_import_comments.py can
        # restitch reply chains: a reply's parent is another comment in this same
        # export (a self-reply, matched via these ids). A reply to someone else's
        # comment has a parent outside the export, which the reader does not
        # place (even when re-importing into the database this came from).
        # Meaningless noise for any other reader; never used as an API id.
        "id": comment.id,
        "parent_id": comment.parent_id,
        "text": comment.text,
        **title_ref(titles.get(title_id)),
        "season": season,
        "episode": episode,
        "is_reply": comment.parent_id is not None,
        "created_at": iso(comment.created_at),
    }


def comments(user: User, db: Session) -> list[dict]:
    """Every comment of ``user``, in a fixed handful of queries however many."""
    own = db.query(Comment).filter(Comment.user_id == user.id).order_by(Comment.created_at, Comment.id).all()
    scopes = root_scopes(db, own)
    title_ids = {title_id for title_id, _, _ in scopes.values()}
    titles = {t.id: t for t in db.query(Title).filter(Title.id.in_(title_ids))} if title_ids else {}
    return [_comment(comment, scopes[comment.id], titles) for comment in own]


def _usernames(query) -> list[str]:
    return [username for (username,) in query]


def social(user: User, db: Session) -> dict:
    """Who the user follows, is followed by and blocks. Blocks made BY others
    against this user are not theirs to export."""
    blocked = (
        db.query(User.username, UserBlock.created_at)
        .join(UserBlock, UserBlock.blocked_id == User.id)
        .filter(UserBlock.blocker_id == user.id)
        .order_by(UserBlock.created_at)
    )
    return {
        "following": _usernames(
            db.query(User.username).join(Follow, Follow.followed_id == User.id).filter(Follow.follower_id == user.id)
        ),
        "followers": _usernames(
            db.query(User.username).join(Follow, Follow.follower_id == User.id).filter(Follow.followed_id == user.id)
        ),
        "blocked_users": [{"username": username, "blocked_at": iso(at)} for username, at in blocked],
    }


def lists(user: User, db: Session) -> list[dict]:
    own = (
        db.query(List)
        .options(selectinload(List.items).joinedload(ListItem.title_ref))
        .filter(List.user_id == user.id)
        .order_by(List.created_at)
    )
    return [
        {
            "name": lst.name,
            "created_at": iso(lst.created_at),
            "updated_at": iso(lst.updated_at),
            "items": [title_ref(item.title_ref) for item in sorted(lst.items, key=lambda item: item.position)],
        }
        for lst in own
    ]


def reviews(user: User, db: Session) -> list[dict]:
    own = db.query(Review).options(joinedload(Review.title_ref)).filter(Review.user_id == user.id)
    return [
        {
            **title_ref(review.title_ref),
            "text": review.text,
            "rating": review.rating,
            "created_at": iso(review.created_at),
            "updated_at": iso(review.updated_at),
        }
        for review in own.order_by(Review.created_at)
    ]


def badges(user: User, db: Session) -> dict:
    """The badges earned and the daily streak, to keep a copy of: an import never reads them,
    since anyone could write themselves a badge into the file."""
    rows = (
        db.query(UserBadge, Title)
        .outerjoin(Title, Title.id == UserBadge.title_id)
        .filter(UserBadge.user_id == user.id)
        .order_by(UserBadge.earned_at, UserBadge.id)
    )
    streak = db.get(UserStreak, user.id)
    return {
        "badges": [
            {
                "badge": badge.badge_code,
                "tier": badge.tier,
                "earned_at": iso(badge.earned_at),
                "showcase_position": badge.showcase_position,
                "title": title_ref(title) if title else None,
            }
            for badge, title in rows
        ],
        "daily_streak": streak
        and {"last_day": streak.last_day.isoformat(), "run_days": streak.run_days, "longest": streak.longest},
    }


def _reactions(user: User, db: Session) -> dict:
    """What the user liked, disliked and reported. Named by row id: the
    content and its author are other people's data."""
    return {
        "comment_reactions": [
            {"comment_id": r.comment_id, "value": r.value}
            for r in db.query(CommentLike).filter(CommentLike.user_id == user.id)
        ],
        "review_reactions": [
            {"review_id": r.review_id, "value": r.value}
            for r in db.query(ReviewLike).filter(ReviewLike.user_id == user.id)
        ],
        "comment_reports": [
            {"comment_id": r.comment_id, "reason": r.reason, "created_at": iso(r.created_at)}
            for r in db.query(CommentReport).filter(CommentReport.user_id == user.id)
        ],
        "review_reports": [
            {"review_id": r.review_id, "reason": r.reason, "created_at": iso(r.created_at)}
            for r in db.query(ReviewReport).filter(ReviewReport.reporter_id == user.id)
        ],
        "profile_reports": [
            {"user_id": r.reported_user_id, "reason": r.reason, "created_at": iso(r.created_at)}
            for r in db.query(UserReport).filter(UserReport.reporter_id == user.id)
        ],
    }


def activity(user: User, db: Session) -> dict:
    notifications = db.query(Notification).filter(Notification.user_id == user.id).order_by(Notification.created_at)
    logins = db.query(LoginEvent.created_at).filter(LoginEvent.user_id == user.id).order_by(LoginEvent.created_at)
    days = db.query(RequestDay).filter(RequestDay.user_id == user.id).order_by(RequestDay.day)
    return {
        **_reactions(user, db),
        "notifications": [
            {"kind": n.kind, "title": n.title, "body": n.body, "read": n.read, "created_at": iso(n.created_at)}
            for n in notifications
        ],
        "logins": [iso(at) for (at,) in logins],
        "requests_per_day": [{"day": d.day.isoformat(), "count": d.count} for d in days],
        "requests_per_endpoint": [
            {"method": s.method, "path": s.path, "count": s.count, "last_at": iso(s.last_at)}
            for s in db.query(EndpointStat).filter(EndpointStat.user_id == user.id)
        ],
    }
