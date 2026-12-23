#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:48.974554
Revised: 2026/12/23 18:34:39.419370

When badges are worked out: after a watch is saved, and for everything a user
did before (backfill). The only door the routers use.
"""

import logging
from collections.abc import Callable
from datetime import timedelta

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..badge_models import UserStreak
from ..events import publish as publish_event
from ..models import User, utcnow
from . import store, streak
from .live import Tally, live_tallies
from .queries import marked_watches

_log = logging.getLogger("renar_backend.badges")
EVENT = "badge_earned"

Evaluator = Callable[[Session, int], list[Tally]]
# An account's first evaluation tells only the tiers reached this recently: the rest were earned before badges existed.
_NEWS = timedelta(days=1)


def evaluate_live(db: Session, user_id: int) -> list[Tally]:
    """The live badges and the stored streak, from one read of the watches."""
    watches = marked_watches(db, user_id)
    store.save_streak(db, user_id, streak.last_run(w.local_day for w in watches))
    return live_tallies(db, watches)


# Every rule that awards badges: (db, user_id) -> tallies.
EVALUATORS: tuple[Evaluator, ...] = (evaluate_live,)


def evaluate(db: Session, user_id: int, *, silent: bool = False) -> list[store.Award]:
    """Award whatever the user has reached and doesn't have, and commit.
    Holds the user's row, so two saves at once take turns and the second one
    sees the first one's watch. ``silent``: on the shelf, with nobody told. An
    account never worked out before (its first watch can come before the
    backfill does) is told only what it has just earned."""
    user = db.scalar(select(User).where(User.id == user_id).with_for_update(key_share=True))
    if user is None:  # deleted meanwhile
        db.rollback()
        return []
    known = db.get(UserStreak, user_id) is not None  # every evaluation with a watch stores the streak
    told_from = None if known else utcnow() - _NEWS

    def give(award: store.Award) -> bool:
        is_news = not silent and (told_from is None or award.earned_at >= told_from)
        return store.award(db, user, award) if is_news else store.award_silently(db, user, award)

    tallies = [tally for evaluator in EVALUATORS for tally in evaluator(db, user_id)]
    given = [award for award in store.new_awards(db, user_id, tallies) if give(award)]
    db.commit()
    return given


def after_watch(db: Session, user_id: int) -> None:
    """Call after the commit of a change to the user's watches. A failure is
    logged and never undoes or refuses the watch."""
    try:
        given = evaluate(db, user_id)
    except Exception:
        db.rollback()
        _log.exception("badges not worked out for user=%s", user_id)
        return
    if given:
        publish_event(user_id, EVENT)
        publish_event(user_id, "notification_changed")
