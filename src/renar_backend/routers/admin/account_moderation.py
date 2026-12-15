#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/22 01:51:03.060053
Revised: 2026/12/10 02:51:24.255264

Admin measures on a whole account: ban and unban, withdraw and restore the
right to post reviews, and delete the account. Each measure records a
moderation decision and e-mails the user the reasons (moderation/
decisions.py); lifting a measure ends its decision, which starts the
decision's 6-month retention. The measures themselves are in
moderation/account_measures.py, shared with the server's commands.
"""

import logging

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException
from fastapi.responses import RedirectResponse
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import User
from ...moderation import account_measures
from ...users.auth import require_admin as _require_admin
from ._html import _P
from ._moderation_form import DecisionForm, decision_form, optional_decision_form
from ._refusal import http_refusals

router = APIRouter()
_log = logging.getLogger(__name__)


def _user_or_404(db: Session, user_id: int) -> User:
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    return user


@router.post("/users/{user_id}/ban", include_in_schema=False)
def ban_user(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(decision_form),
    db: Session = Depends(get_db),
):
    user = _user_or_404(db, user_id)
    with http_refusals():
        account_measures.ban(db, user, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s banned user id=%s", decision.admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)


@router.post("/users/{user_id}/unban", include_in_schema=False)
def unban_user(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    account_measures.unban(db, _user_or_404(db, user_id))
    _log.info("admin=%s unbanned user id=%s", admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)


@router.post("/users/{user_id}/whitelist-review", include_in_schema=False)
def whitelist_review(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    account_measures.whitelist_review(db, _user_or_404(db, user_id))
    _log.info("admin=%s added user id=%s to reviewer whitelist", admin_user, user_id)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/unwhitelist-review", include_in_schema=False)
def unwhitelist_review(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(optional_decision_form),
    db: Session = Depends(get_db),
):
    """Withdraw review rights; with a reason it's a moderation measure."""
    user = _user_or_404(db, user_id)
    with http_refusals():
        account_measures.unwhitelist_review(db, user, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s removed user id=%s from reviewer whitelist", decision.admin_user, user_id)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/delete", include_in_schema=False)
def delete_user(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(optional_decision_form),
    db: Session = Depends(get_db),
):
    """Delete the account; with a reason it's a moderation measure."""
    user = _user_or_404(db, user_id)
    with http_refusals():
        account_measures.delete_account(db, user, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s deleted user id=%s", decision.admin_user, user_id)
    return RedirectResponse(f"{_P}/users", status_code=303)
