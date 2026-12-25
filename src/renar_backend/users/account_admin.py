#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.371916
Revised: 2026/12/25 21:01:47.034942

An operator's changes to one account that aren't moderation measures:
premium time, the verified badge, the password, onboarding. The admin
panel's user page (routers/admin/users.py) and the server's commands
(user_cli.py, user_status_cli.py) both call these, so the two can't drift.

Each commits; a refusal is an ActionRefused (refusal.py). The caller logs
what was done, naming who did it.
"""

from dataclasses import dataclass
from datetime import UTC, date, datetime, time, timedelta

from sqlalchemy.orm import Session

from ..models import User, utcnow
from ..refusal import ActionRefused
from ..schemas import BCRYPT_MAX_PASSWORD_BYTES
from . import admin_devices
from .auth import hash_password

# Sentinel for a permanent grant: is_premium checks premium_until > utcnow(),
# there's no separate boolean, so "forever" is just a date past any realistic
# lapse. datetime.max itself doesn't round-trip through every DB driver.
PREMIUM_FOREVER = datetime(9999, 1, 1, tzinfo=UTC)

# The registration floor; bcrypt refuses more than BCRYPT_MAX_PASSWORD_BYTES.
PASSWORD_MIN = 8


@dataclass(frozen=True)
class PremiumGrant:
    """A premium grant: days more, until a calendar date, or forever."""

    days: int | None = None
    until_date: date | None = None
    forever: bool = False


def _extended_until(user: User, days: int) -> datetime:
    # There is deliberately no *upper* bound on days — see test_premium.py's
    # test_admin_grant_premium_large_days_allowed: the old 3650-day cap
    # was an arbitrary sanity limit, not a real constraint.
    if days < 1:
        raise ActionRefused(422, "days must be at least 1")
    # extend from whichever is later: an active subscription keeps its
    # remaining time, a lapsed one restarts from now
    base = user.premium_until if user.is_premium else utcnow()
    # Clamp instead of overflowing. Two ways this used to 500, both
    # fuzz-discovered and neither reachable by the DataError handler in
    # main.py (they're plain Python OverflowErrors, raised before any DB
    # write): `base` already at the PREMIUM_FOREVER sentinel (9999-01-01)
    # so adding even one day leaves datetime's range, and a `days` value
    # so large that `timedelta(days=days)` can't be constructed at all
    # (timedelta.max is ~10**9 days). Comparing the plain integers first
    # avoids building the timedelta in either case — `remaining_days` is
    # never more than ~2.9M, so any grant at or beyond it is a permanent
    # one, and topping up an already-permanent subscription just leaves
    # it permanent.
    remaining_days = (PREMIUM_FOREVER - base).days
    return base + timedelta(days=days) if days < remaining_days else max(base, PREMIUM_FOREVER)


def _new_premium_until(user: User, grant: PremiumGrant) -> datetime:
    if grant.forever:
        return PREMIUM_FOREVER
    if grant.until_date is not None:
        new_until = datetime.combine(grant.until_date, time.min, tzinfo=UTC)
        if new_until <= utcnow():
            raise ActionRefused(422, "until_date must be in the future")
        return new_until
    if grant.days is not None:
        return _extended_until(user, grant.days)
    raise ActionRefused(422, "one of days, until_date, forever is required")


def grant_premium(db: Session, user: User, grant: PremiumGrant) -> datetime:
    """Give ``user`` premium as ``grant`` says; returns the new end."""
    until = _new_premium_until(user, grant)
    user.premium_until = until
    db.commit()
    return until


def revoke_premium(db: Session, user: User) -> None:
    user.premium_until = None
    db.commit()


def verify(db: Session, user: User) -> None:
    """Give the verified badge; a pending request is answered by it."""
    user.verified = True
    user.verification_requested = False
    db.commit()


def unverify(db: Session, user: User) -> None:
    user.verified = False
    user.verification_requested = False
    db.commit()


def deny_verification(db: Session, user: User) -> None:
    user.verification_requested = False
    db.commit()


def set_password(db: Session, user: User, password: str) -> None:
    """Replace the password; an admin's paired phones go with the old one."""
    if len(password) < PASSWORD_MIN or len(password.encode()) > BCRYPT_MAX_PASSWORD_BYTES:
        raise ActionRefused(422, "Password must be 8-72 characters")
    hashed = hash_password(password)
    # The row first, the date after: a sign-in finishing meanwhile is dated before it.
    # key_share, as in credentials.lock_unchanged.
    db.query(User.id).filter(User.id == user.id).with_for_update(key_share=True).first()
    user.password_hash = hashed
    user.password_changed_at = utcnow()
    admin_devices.forget_all(db, user.id)
    db.commit()


def reset_onboarding(db: Session, user: User) -> None:
    """Show the welcome screens again at the next sign-in."""
    user.has_seen_welcome = False
    db.commit()
