#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:52.490561
Revised: 2026/12/23 15:00:45.746029

Badges: the catalog, the caller's shelf and cards, another user's shelf, and
the two premium extras (progress and showcase).
"""

from datetime import date, timedelta

from fastapi import APIRouter, Depends, HTTPException, Path
from sqlalchemy.orm import Session

from ..badges import shelf
from ..badges.catalog import CATALOG, STREAK_MILESTONES
from ..database import get_db
from ..models import User, utcnow
from ..refusal import ActionRefused
from ..schemas import PG_INT32_MAX
from ..schemas.badges import (
    BadgeKindOut,
    BadgeProgressOut,
    BadgeShelfOut,
    BadgeShowcaseSet,
    BadgesSeen,
    BadgesSeenOut,
    MyBadgeOut,
    MyBadgeShelfOut,
)
from ..users.auth import get_current_user, require_premium
from ..users.premium import PremiumFeature, feature_enabled
from ._client_clock import client_utc_offset
from .social import visible_user_or_404

router = APIRouter(tags=["badges"])


def _local_today(utc_offset: int | None = Depends(client_utc_offset)) -> date:
    """Today on the caller's clock; UTC when their app sends none."""
    return (utcnow() + timedelta(minutes=utc_offset or 0)).date()


def _perk(feature: PremiumFeature):
    """A premium account, while the admin has ``feature`` on; else 403."""

    def allowed(user: User = Depends(require_premium)) -> User:
        if not feature_enabled(feature):
            raise HTTPException(status_code=403, detail="This premium feature is currently disabled")
        return user

    return allowed


_PROGRESS_USER = Depends(_perk("badge_progress"))
_SHOWCASE_USER = Depends(_perk("badge_showcase"))


@router.get("/badges/catalog", response_model=list[BadgeKindOut])
def badge_catalog():
    """Every badge that can be earned. Public."""
    return [
        {"code": b.code, "subject": b.subject, "thresholds": b.thresholds or STREAK_MILESTONES}
        for b in CATALOG.values()
    ]


@router.get("/badges/mine", response_model=MyBadgeShelfOut)
def my_badges(
    db: Session = Depends(get_db), user: User = Depends(get_current_user), today: date = Depends(_local_today)
):
    return {"badges": shelf.shelf(db, user), "streak": shelf.streak_of(db, user.id, today)}


@router.get("/badges/unseen", response_model=list[MyBadgeOut])
def unseen_badges(db: Session = Depends(get_db), user: User = Depends(get_current_user)):
    """The badges whose card the app still has to show, in the order earned."""
    return shelf.unseen(db, user)


@router.post("/badges/seen", response_model=BadgesSeenOut)
def mark_badges_seen(data: BadgesSeen, db: Session = Depends(get_db), user: User = Depends(get_current_user)):
    return shelf.mark_seen(db, user.id, data.ids)


@router.get("/badges/progress", response_model=list[BadgeProgressOut])
def badge_progress(
    db: Session = Depends(get_db),
    user: User = _PROGRESS_USER,
    today: date = Depends(_local_today),
):
    return shelf.progress(db, user.id, today)


@router.put("/badges/showcase", response_model=MyBadgeShelfOut)
def set_badge_showcase(
    data: BadgeShowcaseSet,
    db: Session = Depends(get_db),
    user: User = _SHOWCASE_USER,
    today: date = Depends(_local_today),
):
    """The badges shown first, in this order; answers with the shelf as it is now."""
    try:
        shelf.set_showcase(db, user.id, data.badge_ids)
    except ActionRefused as exc:
        raise HTTPException(status_code=exc.status, detail=exc.detail) from exc
    return my_badges(db, user, today)


@router.get("/users/{user_id}/badges", response_model=BadgeShelfOut)
def user_badges(
    user_id: int = Path(ge=1, le=PG_INT32_MAX),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
    today: date = Depends(_local_today),
):
    """The shelf of anyone whose profile the caller may see."""
    owner = visible_user_or_404(user_id, me, db)
    return {"badges": shelf.shelf(db, owner), "streak": shelf.streak_of(db, owner.id, today)}
