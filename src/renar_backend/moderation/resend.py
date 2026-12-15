#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.504443
Revised: 2026/12/14 04:33:16.567132

Sending a decision's e-mails again: the statement of reasons to the user, and
the outcome to each reporter, when either failed, was never sent (no mail
key), or was lost to a restart. Only what isn't sent yet is sent again: a
statement already delivered is never re-sent, and neither is a reporter's
outcome that was. The admin Decisions page (routers/admin/decisions.py) and
the ``decision-resend`` command (report_cli.py) both call ``resend``.
"""

from sqlalchemy.orm import Session

from ..models import MailStatus, ModerationAction, ModerationDecision, User
from ..refusal import ActionRefused
from .decisions import Recipient, claim_send, release_claim, send_statements, sending

_RESENDABLE = frozenset({MailStatus.failed, MailStatus.not_configured})


def lost(decision: ModerationDecision) -> bool:
    """Still pending, but nothing in this process is sending it: a restart
    or a crash took the e-mail with it."""
    return decision.email_status is MailStatus.pending and not sending(decision.id)


def _user_due(decision: ModerationDecision, has_user: bool) -> bool:
    """The user's statement still needs sending (and its account is there)."""
    return has_user and (decision.email_status in _RESENDABLE or lost(decision))


def _reporters_due(decision: ModerationDecision) -> bool:
    """Some reporter's outcome isn't sent, and nothing in this process is sending it."""
    return not sending(decision.id) and any(r.email_status is not MailStatus.sent for r in decision.reporters)


def resendable(decision: ModerationDecision) -> bool:
    return _user_due(decision, decision.user_id is not None) or _reporters_due(decision)


CANNOT_RESEND = "This statement can't be sent again"
NAME_NOT_RECORDED = "This statement can't be sent again: the name it gave wasn't recorded"


def _refusal(decision: ModerationDecision, user: User | None) -> str | None:
    """Why nothing can be sent again, or None. Checked before a send is claimed,
    so a refusal never leaves a claim held."""
    if not (_user_due(decision, user is not None) or _reporters_due(decision)):
        return CANNOT_RESEND
    name_missing = decision.action is ModerationAction.username_reset and decision.new_username is None
    if name_missing and _user_due(decision, user is not None):
        return NAME_NOT_RECORDED
    return None


def resend(db: Session, decision_id: int, background_tasks) -> None:
    """Send what is still due again: the user's statement to the user's current
    address, naming the name the decision recorded, and the outcome to each
    reporter not yet reached. Refused when there's no such decision (404) or
    nothing can be sent (409): all sent, not needed, a send already running, or
    the account gone and no reporter left to tell."""
    decision = db.get(ModerationDecision, decision_id)
    if decision is None:
        raise ActionRefused(404, "Decision not found")
    user = db.get(User, decision.user_id) if decision.user_id is not None else None
    if (refusal := _refusal(decision, user)) is not None:
        raise ActionRefused(409, refusal)
    # Read before the claim: a held claim makes the pending statement look sent-elsewhere.
    user_due = _user_due(decision, user is not None)
    if not claim_send(decision.id):
        raise ActionRefused(409, CANNOT_RESEND)
    try:
        if user_due:
            decision.email_status = MailStatus.pending
        db.commit()
    except BaseException:
        db.rollback()
        release_claim(decision.id)
        raise
    background_tasks.add_task(
        send_statements,
        decision.id,
        Recipient.of(user) if user_due else None,
        new_username=decision.new_username or "",
    )
