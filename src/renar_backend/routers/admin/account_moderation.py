#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/22 01:51:03.060053
Revised: 2026/12/08 21:35:42.569697

Admin measures on a whole account: ban and unban, withdraw and restore the
right to post reviews, and delete the account. Each measure records a
moderation decision and e-mails the user the reasons (moderation/
decisions.py); lifting a measure ends its decision, which starts the
decision's 6-month retention.
"""

import logging

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException
from fastapi.responses import RedirectResponse
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ...database import get_db, is_unique_violation
from ...models import ModerationAction, ReviewWhitelist, User, UserReport
from ...moderation.decisions import Measure, end_measure, profile_reporters, record_and_notify
from ...users import accounts, admin_devices
from ...users.admin_accounts import AdminAccountError, refuse_if_last_admin
from ...users.auth import require_admin as _require_admin
from ._html import _P
from ._moderation_form import DecisionForm, decision_form, optional_decision_form, optional_reason, parse_reason

router = APIRouter()
_log = logging.getLogger(__name__)
_WHITELIST_CONSTRAINT = "uq_review_whitelist_user_id"  # models.ReviewWhitelist


def _user_or_404(db: Session, user_id: int) -> User:
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    return user


def _profile_measure(db: Session, user: User, action: ModerationAction, *, decision: DecisionForm) -> Measure:
    """A measure on ``user``'s account; anyone who reported the profile is
    told the outcome, and their reports are then cleared by the caller."""
    return Measure(
        action=action,
        reason=parse_reason(action, decision.reason),
        moderator=decision.admin_user,
        user=user,
        details=decision.details,
        reporters=profile_reporters(db, user.id),
    )


@router.post("/users/{user_id}/ban", include_in_schema=False)
def ban_user(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(decision_form),
    db: Session = Depends(get_db),
):
    admin_user = decision.admin_user
    user = _user_or_404(db, user_id)
    measure = _profile_measure(db, user, ModerationAction.account_suspended, decision=decision)
    record_and_notify(db, measure, background_tasks)
    user.banned = True
    user.ban_reason = f"banned by admin={admin_user}"
    admin_devices.forget_all(db, user_id)
    db.query(UserReport).filter(UserReport.reported_user_id == user_id).delete(synchronize_session=False)
    db.commit()
    _log.info("admin=%s banned user id=%s", admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)


@router.post("/users/{user_id}/unban", include_in_schema=False)
def unban_user(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = _user_or_404(db, user_id)
    user.banned = False
    user.ban_reason = None
    end_measure(db, user_id, ModerationAction.account_suspended)
    db.commit()
    _log.info("admin=%s unbanned user id=%s", admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)


@router.post("/users/{user_id}/whitelist-review", include_in_schema=False)
def whitelist_review(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    _user_or_404(db, user_id)
    end_measure(db, user_id, ModerationAction.review_rights_withdrawn)
    if not db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).first():
        db.add(ReviewWhitelist(user_id=user_id))
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, _WHITELIST_CONSTRAINT):
            raise
        # double-submit race: the other request already whitelisted this user
    _log.info("admin=%s added user id=%s to reviewer whitelist", admin_user, user_id)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/unwhitelist-review", include_in_schema=False)
def unwhitelist_review(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(optional_decision_form),
    db: Session = Depends(get_db),
):
    """Withdraw review rights. With a reason it's a moderation measure and
    the user is told; "Not a moderation measure" records nothing."""
    admin_user = decision.admin_user
    user = _user_or_404(db, user_id)
    action = ModerationAction.review_rights_withdrawn
    picked = optional_reason(action, decision.reason)
    if picked is not None:
        measure = Measure(action=action, reason=picked, moderator=admin_user, user=user, details=decision.details)
        record_and_notify(db, measure, background_tasks)
    db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).delete(synchronize_session=False)
    db.commit()
    _log.info("admin=%s removed user id=%s from reviewer whitelist", admin_user, user_id)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/delete", include_in_schema=False)
def delete_user(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(optional_decision_form),
    db: Session = Depends(get_db),
):
    """Delete the account. With a reason it's a moderation measure (the
    account is closed for a breach) and the user and the profile's
    reporters are told; "Not a moderation measure" (deleted on request)
    records nothing."""
    admin_user = decision.admin_user
    user = _user_or_404(db, user_id)
    try:
        refuse_if_last_admin(db, user)
    except AdminAccountError as exc:
        db.rollback()
        raise HTTPException(status_code=409, detail=str(exc)) from exc
    action = ModerationAction.account_closed
    if optional_reason(action, decision.reason) is not None:
        measure = _profile_measure(db, user, action, decision=decision)
        record_and_notify(db, measure, background_tasks)
    accounts.delete_account(user, db)
    _log.info("admin=%s deleted user id=%s", admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)
