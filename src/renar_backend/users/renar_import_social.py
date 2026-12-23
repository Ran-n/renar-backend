#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.484240
Revised: 2026/12/23 13:25:46.322175

The social part of a Renar-export import (social.json): the block list and the
following list. A block keeps the date it was made. Blocks go first, so a follow across a block (restored or already
standing) is skipped instead of undoing it. The export's followers are not read:
they record other accounts' choice to follow this one, which isn't this account's
to recreate.
"""

from collections import Counter

from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..database import is_foreign_key_violation
from ..models import Follow, User
from ..social.blocks import block_user, is_hidden, lock_pair
from ..social.errors import TargetGone
from .import_limits import log_dropped, plain_text
from .import_readers import json_objects, past_stamp
from .renar_import_run import ImportRun
from .username_key import username_key


def _account_id(db: Session, username: object) -> int | None:
    name = plain_text(username)
    return db.query(User.id).filter(User.username_key == username_key(name)).scalar() if name else None


def _import_blocks(db: Session, run: ImportRun, social: dict) -> None:
    """Re-apply the export's block list. Losing it would quietly put blocked
    people back in view, so it is restored like any other own decision."""
    dropped: Counter[str] = Counter()
    for entry in json_objects(social.get("blocked_users")):
        target = _account_id(db, entry.get("username"))
        if target is None or target == run.user_id:
            dropped["blocks of an account that is gone, renamed or the user's own"] += 1
            continue
        try:
            added = block_user(db, run.user_id, target, made_at=past_stamp(entry.get("blocked_at")))
        except TargetGone:  # the account was deleted while the import ran
            dropped["blocks of an account that is gone, renamed or the user's own"] += 1
            continue
        if added:
            run.summary["blocks"] += 1
    log_dropped(run.user_id, "block list", dropped)


def _add_follow(db: Session, user_id: int, target: int) -> bool:
    """Follow `target` unless the pair already exists: the user may have followed it in the app
    since the run's snapshot of the follows, and that follow is kept. Returns whether one was made."""
    # RETURNING: a conflicting row returns nothing, so an insert is told apart by its returned id
    # (the rowcount of an ORM-enabled insert is not reliable here).
    new_id = db.execute(
        pg_insert(Follow)
        .values(follower_id=user_id, followed_id=target)
        .on_conflict_do_nothing(constraint="uq_follow_pair")
        .returning(Follow.id)
    ).scalar()
    return new_id is not None


_UNFOLLOWABLE = "follows of an account that is gone, renamed, blocked, suspended or the user's own"


def _follow_one(db: Session, user_id: int, target: int) -> str | None:
    """Follow `target` as the app's follow does: under the pair's lock, so a block
    the user makes meanwhile is seen, and only an account visible to the user.
    Commits. Returns "made", "existing", or None when the account can't be followed."""
    lock_pair(db, user_id, target)
    if is_hidden(db, user_id, target):
        db.commit()  # ends the transaction, and so the pair's lock
        return None
    try:
        with db.begin_nested():
            made = _add_follow(db, user_id, target)
    except IntegrityError as exc:
        if not is_foreign_key_violation(exc):
            raise
        made = None  # the account was deleted while the import ran
    db.commit()
    return None if made is None else ("made" if made else "existing")


def _import_follows(db: Session, run: ImportRun, following: list) -> None:
    user_id = run.user_id
    dropped: Counter[str] = Counter()
    run.report(stage="Restoring follows", done=0, total=len(following))
    for n, username in enumerate(following, 1):
        if n % 50 == 0:
            run.report(done=n)
        target = _account_id(db, username)
        outcome = None if target is None or target == user_id else _follow_one(db, user_id, target)
        if outcome is None:
            dropped[_UNFOLLOWABLE] += 1
        run.summary["follows" if outcome == "made" else "follows_skipped"] += 1
    log_dropped(user_id, "follows", dropped)
    db.commit()


def import_social(db: Session, run: ImportRun, social: dict) -> None:
    """The export's blocks, then its follows (`social` is the file's object, or empty)."""
    _import_blocks(db, run, social)
    following = social.get("following")
    _import_follows(db, run, following if isinstance(following, list) else [])
