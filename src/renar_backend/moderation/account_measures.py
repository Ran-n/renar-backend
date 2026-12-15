#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.629500
Revised: 2026/12/14 18:46:26.113967

Measures on a whole account: ban and unban, withdraw and restore the right
to post reviews, and delete the account. The admin panel
(routers/admin/account_moderation.py) and the server's commands
(moderation_cli.py, user_cli.py) both call these, so the two can't drift.

Each measure records a moderation decision and e-mails the user the reasons
(decisions.py), through ``background_tasks`` (a command passes one that
sends at once); lifting a measure ends its decision, which starts the
decision's 6-month retention. A measure runs in one moderation transaction:
the account row is locked and read again first, so a double submit sees the
measure already in force (409) instead of recording it twice, and a failure
after the decision rolls the decision back too. A refusal is an ActionRefused.
The caller logs what was done, naming who did it.
"""

import logging
from collections.abc import Callable

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..database import is_unique_violation
from ..models import ModerationAction, ReviewWhitelist, User, UserReport
from ..refusal import ActionRefused
from ..users import accounts, admin_devices
from ..users.admin_accounts import AdminAccountError, refuse_if_last_admin, refuse_if_last_unbanned_admin
from .decisions import Measure, end_measure, lock_row, moderation_transaction, profile_reporters
from .reasons import Ruling, optional_reason, parse_reason

_WHITELIST_CONSTRAINT = "uq_review_whitelist_user_id"  # models.ReviewWhitelist
_log = logging.getLogger(__name__)


def _profile_measure(db: Session, user: User, action: ModerationAction, *, ruling: Ruling) -> Measure:
    """A measure on ``user``'s account; anyone who reported the profile is
    told the outcome, and their reports are then cleared by the caller."""
    return Measure(
        action=action,
        reason=parse_reason(action, ruling.reason),
        moderator=ruling.moderator,
        user=user,
        details=ruling.details,
        reporters=profile_reporters(db, user.id),
    )


def _locked_account(db: Session, user: User) -> User:
    """The account, locked and read again; refused (404) when it's gone."""
    account = lock_row(db, User, user.id)
    if account is None:
        raise ActionRefused(404, "User not found")
    return account


def _admin_check(db: Session, check: Callable[[Session, User], None], user: User) -> None:
    """Run an admin-row check (it locks the admin rows first, before the account
    row); a refusal rolls back and answers 409."""
    try:
        check(db, user)
    except AdminAccountError as exc:
        db.rollback()
        raise ActionRefused(409, str(exc)) from exc


def ban(db: Session, user: User, ruling: Ruling, *, background_tasks) -> None:
    """Suspend the account: signed out, no sign-in, the reasons e-mailed.
    Refused (409) for the last admin who can sign in, and (409) when the account
    is already banned (a double submit). Only the reports of the reporters the
    decision told are cleared; one filed since stays open. The admin rows are
    locked before the account row, the order every admin change uses."""
    _admin_check(db, refuse_if_last_unbanned_admin, user)
    account = _locked_account(db, user)
    if account.banned:
        raise ActionRefused(409, "This account is already banned")
    measure = _profile_measure(db, account, ModerationAction.account_suspended, ruling=ruling)
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        account.banned = True
        account.ban_reason = f"banned by admin={ruling.moderator}"
        admin_devices.forget_all(db, account.id)
        told = [reporter.user_id for reporter in measure.reporters]
        db.query(UserReport).filter(UserReport.reported_user_id == account.id, UserReport.reporter_id.in_(told)).delete(
            synchronize_session=False
        )


def unban(db: Session, user: User) -> None:
    user.banned = False
    user.ban_reason = None
    end_measure(db, user.id, ModerationAction.account_suspended)
    db.commit()


def whitelist_review(db: Session, user: User) -> None:
    """Let the account post reviews again (or for the first time)."""
    end_measure(db, user.id, ModerationAction.review_rights_withdrawn)
    if not db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user.id).first():
        db.add(ReviewWhitelist(user_id=user.id))
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, _WHITELIST_CONSTRAINT):
            raise
        _log.info("review rights of user id=%s were already restored (a concurrent request won)", user.id)


def unwhitelist_review(db: Session, user: User, ruling: Ruling, *, background_tasks) -> None:
    """Withdraw review rights. Refused (409) when the account has none, so a
    double submit records nothing twice. With a reason it's a moderation
    measure and the user is told; "Not a moderation measure" records nothing."""
    action = ModerationAction.review_rights_withdrawn
    picked = optional_reason(action, ruling.reason)
    account = _locked_account(db, user)
    with moderation_transaction(db, background_tasks) as ledger:
        removed = (
            db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == account.id).delete(synchronize_session=False)
        )
        if removed == 0:
            raise ActionRefused(409, "This account is not on the review whitelist")
        if picked is not None:
            ledger.record(
                Measure(action=action, reason=picked, moderator=ruling.moderator, user=account, details=ruling.details)
            )


def delete_account(db: Session, user: User, ruling: Ruling, *, background_tasks) -> None:
    """Delete the account. With a reason it's a moderation measure (the
    account is closed for a breach) and the user and the profile's
    reporters are told; "Not a moderation measure" (deleted on request)
    records nothing. Refused (409) for the last admin account. The deletion
    itself commits, and that commit carries the decision with it. The admin
    rows are locked before the account row."""
    _admin_check(db, refuse_if_last_admin, user)
    account = _locked_account(db, user)
    action = ModerationAction.account_closed
    with moderation_transaction(db, background_tasks) as ledger:
        if optional_reason(action, ruling.reason) is not None:
            ledger.record(_profile_measure(db, account, action, ruling=ruling))
        accounts.delete_account(account, db)
