#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.694118
Revised: 2026/12/14 04:33:15.744125

The life of a registration invite code made by an operator: create, revoke,
restore, give an expired one a new expiry, reset its uses, delete. The admin
panel's Invite Codes page (routers/admin/invites.py) and the server's
``invite-*`` commands (invite_cli.py) both call these, so the two can't
drift.

Each commits; a refusal is an ActionRefused. The caller logs what was done
with the code's id, never the code itself (it lets anyone register).
"""

import secrets
from datetime import UTC, datetime

from sqlalchemy.orm import Session

from .models import InviteCode
from .refusal import ActionRefused
from .schemas.common import PG_INT32_MAX

_CODE_BYTES = 10


def parse_expires_at(expires_at: str | None) -> datetime | None:
    """An ISO 8601 date or time; empty means never. A time with no offset
    is UTC; one with an offset is converted to UTC, not overwritten."""
    if not expires_at:
        return None
    try:
        parsed = datetime.fromisoformat(expires_at)
        return parsed.astimezone(UTC) if parsed.tzinfo else parsed.replace(tzinfo=UTC)
    except (ValueError, OverflowError) as exc:  # OverflowError: 9999-12-31 with a negative offset
        raise ActionRefused(422, "Invalid expires_at format") from exc


def _parse_max_uses(max_uses: str | None) -> int | None:
    """A whole number from 1 to PG_INT32_MAX (the column's range); empty means unlimited."""
    if not max_uses:
        return None
    try:
        parsed = int(max_uses)
    except ValueError as exc:
        raise ActionRefused(422, "max_uses must be a whole number") from exc
    if parsed < 1:
        raise ActionRefused(422, "max_uses must be at least 1")
    if parsed > PG_INT32_MAX:
        raise ActionRefused(422, f"max_uses must be at most {PG_INT32_MAX}")
    return parsed


def create(db: Session, max_uses: str | None, expires_at: str | None, *, admin: str) -> InviteCode:
    """A new code made by ``admin`` (a panel admin's name, or ``shell``)."""
    code = InviteCode(
        code=secrets.token_urlsafe(_CODE_BYTES),
        created_by_user_id=None,
        created_by_admin=admin,
        max_uses=_parse_max_uses(max_uses),
        uses=0,
        expires_at=parse_expires_at(expires_at),
        revoked=False,
    )
    db.add(code)
    db.commit()
    return code


def revoke(db: Session, code: InviteCode) -> None:
    code.revoked = True
    db.commit()


def restore(db: Session, code: InviteCode) -> None:
    """Clear the revoked flag; the code's actual state still depends on
    expiry/uses, same as any other code — this just undoes the revoke."""
    code.revoked = False
    db.commit()


def restore_expiry(db: Session, code: InviteCode, expires_at: str | None) -> datetime | None:
    """Give a time-expired code a new expires_at (or None = never) and reset
    its use count to 0 — a code that expired by time may also have been at
    or near its use cap, so restoring it makes it fully usable again rather
    than immediately falling straight into "exhausted". Returns the new
    expiry."""
    parsed = parse_expires_at(expires_at)
    code.expires_at = parsed
    code.uses = 0
    db.commit()
    return parsed


def reset_uses(db: Session, code: InviteCode) -> None:
    """Reset a usage-exhausted code's use counter to 0; max_uses is left
    untouched and the prior use count isn't preserved anywhere."""
    code.uses = 0
    db.commit()


def delete(db: Session, code: InviteCode) -> None:
    """Permanently remove the row — unlike revoke, this cannot be undone."""
    db.delete(code)
    db.commit()
