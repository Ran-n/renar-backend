#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:07:54.900939
Revised: 2026/12/23 13:07:54.900939

The closed-test tester perks: lifetime premium and the tester mark
(``User.tester_since``, shown beside the name by users/premium.py's flair).

``tester_invites`` holds only the addresses still waiting for an account. The
perks go to the account that proves it owns one: when its e-mailed code is
confirmed (routers/auth.py), or at once if it had proved it already. The
address leaves the list in the same transaction, so each gives the perks once.
An address nobody proved (``email_confirmation_bypassed``) gets nothing: else
anyone could register a tester's address and take the gift.

The server's ``tester-*`` commands (tester_cli.py) manage the list. Not the
achievement badges of docs/badges-and-wrapped.md: this one is given, not earned.
"""

import enum
import logging

from sqlalchemy import delete, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from ..models import TesterInvite, User, utcnow
from .account_admin import PREMIUM_FOREVER
from .credentials import normalize_email

_log = logging.getLogger(__name__)


class Invited(enum.Enum):
    """What adding an address did."""

    WAITING = "waiting for its account"
    GRANTED = "has the tester perks now"
    ALREADY = "had the tester perks already"


def claim(db: Session, user: User) -> bool:
    """Give ``user`` the perks if their address, just proved, is on the list. No commit.

    The flush locks the user's row before the list is read, the order ``invite``
    relies on: whichever of the two runs second sees what the first one wrote."""
    db.flush()
    taken = db.execute(delete(TesterInvite).where(TesterInvite.email == user.email).returning(TesterInvite.email))
    if taken.scalar_one_or_none() is None:
        return False
    user.premium_until = PREMIUM_FOREVER
    if user.tester_since is None:
        user.tester_since = utcnow()
    _log.info("tester perks given to user id=%s", user.id)
    return True


def invite(db: Session, address: str) -> Invited:
    """Put one address on the list, or give the perks at once to the account that proved it. Commits."""
    email = normalize_email(address)
    db.execute(insert(TesterInvite).values(email=email, created_at=utcnow()).on_conflict_do_nothing())
    user = db.scalar(select(User).where(User.email == email).with_for_update(of=User))
    outcome = Invited.WAITING
    if user is not None and user.email_confirmed and not user.email_confirmation_bypassed:
        outcome = Invited.GRANTED if user.tester_since is None else Invited.ALREADY
        claim(db, user)
    db.commit()
    return outcome


def withdraw(db: Session, address: str) -> bool:
    """Take the address off the list and the mark off its account; premium time stays
    (``user-premium --revoke`` takes it). False when there was neither. Commits."""
    email = normalize_email(address)
    waiting = db.execute(delete(TesterInvite).where(TesterInvite.email == email).returning(TesterInvite.email))
    found = waiting.scalar_one_or_none() is not None
    user = db.scalar(select(User).where(User.email == email, User.tester_since.is_not(None)))
    if user is not None:
        user.tester_since = None
        found = True
    db.commit()
    return found


def waiting(db: Session) -> list[TesterInvite]:
    return list(db.scalars(select(TesterInvite).order_by(TesterInvite.created_at, TesterInvite.email)))


def joined(db: Session) -> list[User]:
    return list(db.scalars(select(User).where(User.tester_since.is_not(None)).order_by(User.tester_since, User.id)))
