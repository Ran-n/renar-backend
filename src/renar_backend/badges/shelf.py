#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:51.636980
Revised: 2026/12/23 15:00:49.233578

Reading badges: a user's shelf in the order it is shown, their streak, how
close the next tiers are, and the showcase that puts some first.
"""

from collections.abc import Iterable
from datetime import date

from sqlalchemy import select, update
from sqlalchemy.orm import Session

from ..badge_models import SHOWCASE_MAX, UserBadge, UserStreak
from ..models import Title, User, utcnow
from ..refusal import ActionRefused
from ..users.premium import premium_active
from .catalog import CATALOG, Badge
from .live import Tally, user_tallies
from .streak import Run


def _row(badge: UserBadge, title: Title | None) -> dict:
    return {
        "id": badge.id,
        "code": badge.badge_code,
        "tier": badge.tier,
        "count": CATALOG[badge.badge_code].needed(badge.tier),
        "earned_at": badge.earned_at,
        "seen": badge.seen_at is not None,
        "title": _title(title),
    }


def _title(title: Title | None) -> dict | None:
    return None if title is None else {"id": title.id, "title": title.title}


def shelf(db: Session, user: User) -> list[dict]:
    """Every tier the user earned, newest first, after the ones they chose to
    show first (while premium)."""
    rows = db.execute(
        select(UserBadge, Title)
        .outerjoin(Title, Title.id == UserBadge.title_id)
        .where(UserBadge.user_id == user.id, UserBadge.badge_code.in_(CATALOG))
        .order_by(UserBadge.earned_at.desc(), UserBadge.id.desc())
    )
    earned = [(badge, _row(badge, title)) for badge, title in rows]
    if premium_active(user, "badge_showcase"):  # a stable sort: the rest stays newest first
        earned.sort(key=lambda pair: pair[0].showcase_position or SHOWCASE_MAX + 1)
    return [row for _badge, row in earned]


def streak_of(db: Session, user_id: int, today: date) -> dict:
    """The streak as of ``today``, the reader's local day."""
    row = db.get(UserStreak, user_id)
    if row is None:
        return {"current": 0, "longest": 0}
    return {"current": Run(row.last_day, row.run_days, row.longest).current(today), "longest": row.longest}


def unseen(db: Session, user: User) -> list[dict]:
    """The tiers whose card has not been shown yet, in the order earned."""
    waiting = [b for b in shelf(db, user) if not b["seen"] and CATALOG[b["code"]].opens_card(b["tier"])]
    return sorted(waiting, key=lambda b: (b["earned_at"], b["id"]))


def mark_seen(db: Session, user_id: int, ids: Iterable[int]) -> dict:
    """Mark the user's own badges among ``ids`` as shown. Commits."""
    asked = set(ids)
    own = set(db.scalars(select(UserBadge.id).where(UserBadge.user_id == user_id, UserBadge.id.in_(asked))))
    db.execute(update(UserBadge).where(UserBadge.id.in_(own), UserBadge.seen_at.is_(None)).values(seen_at=utcnow()))
    db.commit()
    return {"marked": len(own), "ignored": len(asked - own)}


def set_showcase(db: Session, user_id: int, badge_ids: list[int]) -> None:
    """Replace the badges shown first, in order; an empty list clears them. Commits."""
    if len(set(badge_ids)) != len(badge_ids):
        raise ActionRefused(422, "A badge can be in the showcase only once")
    # locked, so two saves at once take turns instead of colliding on a position
    db.scalar(select(User.id).where(User.id == user_id).with_for_update(key_share=True))
    badges = {b.id: b for b in db.scalars(select(UserBadge).where(UserBadge.user_id == user_id))}
    if not badges.keys() >= set(badge_ids):
        raise ActionRefused(422, "The showcase can only have badges you earned")
    for badge in badges.values():
        badge.showcase_position = None
    db.flush()  # the places are free before they are given again: each is held by one badge
    for place, badge_id in enumerate(badge_ids, start=1):
        badges[badge_id].showcase_position = place
    db.commit()


def progress(db: Session, user_id: int, today: date) -> list[dict]:
    """For every badge, the user's best count and the next tier's threshold."""
    best: dict[str, Tally] = {}
    for tally in user_tallies(db, user_id):
        code = tally.badge.code
        if code not in best or len(tally.reached) > len(best[code].reached):
            best[code] = tally
    streak = streak_of(db, user_id, today)
    return [
        _streak_progress(badge, streak) if badge.is_streak else _progress(db, badge, best.get(badge.code))
        for badge in CATALOG.values()
    ]


def _progress(db: Session, badge: Badge, best: Tally | None) -> dict:
    count = len(best.reached) if best else 0
    title = db.get(Title, best.title_id) if best and best.title_id is not None else None
    ahead = next((needed for needed in badge.thresholds if needed > count), None)
    return {"code": badge.code, "count": count, "next_threshold": ahead, "title": _title(title)}


def _streak_progress(badge: Badge, streak: dict) -> dict:
    """Towards the first milestone the user never reached: a milestone is
    earned once, so a new run aims past the longest one."""
    ahead = next(days for days, _needed in badge.steps() if days > streak["longest"])
    return {"code": badge.code, "count": streak["current"], "next_threshold": ahead, "title": None}
