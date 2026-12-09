#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 08:50:40.818436
Revised: 2026/12/09 09:52:23.851125

Confirming an action with an authenticator code while already signed in
(Pair a phone, new recovery codes).

The session already proves the password and a code, so a wrong code here is
the admin's slip, not a stranger's guess: it is never an abuse strike (which
bans the IP from the first one). Guesses still have a cap: each one counts
against the account's code budget, the one the sign-in's code step spends, so
a stolen session can't try every code. A code whose time step was already
used, typically the one just typed at sign-in, gets its own message and costs
nothing: it is the right code.
"""

import logging
from dataclasses import dataclass

from fastapi import Request
from sqlalchemy.orm import Session

from ...models import AdminAccount
from ...users import admin_login, security
from ...users.admin_session import AdminUser
from .login import WRONG_CODE
from .login_code import JUST_USED, TOO_MANY_CODES

_log = logging.getLogger(__name__)


@dataclass(frozen=True)
class Refusal:
    """Why a confirming code was refused: the message to show and its status."""

    message: str
    status_code: int


def confirm_with_code(request: Request, db: Session, admin: AdminUser, *, code: str) -> Refusal | None:
    """None when ``code`` confirms the action; otherwise the refusal to show."""
    ip = security.client_ip(request)
    subject = security.admin_code_subject(admin.user_id)
    if not security.reserve_guess(subject, ip):
        _log.warning("admin %s: confirming code under backoff ip=%s", admin.username, ip)
        return Refusal(TOO_MANY_CODES, 429)
    result = admin_login.check_authenticator_code(db, db.get(AdminAccount, admin.user_id), code)
    if result is admin_login.CodeCheck.ACCEPTED:
        security.note_login_success(subject, ip)
        return None
    _log.warning("admin %s: confirming code refused (%s) ip=%s", admin.username, result.value, ip)
    if result is admin_login.CodeCheck.REUSED:
        security.refund_guess(subject, ip)
        return Refusal(JUST_USED, 401)
    return Refusal(WRONG_CODE, 401)
