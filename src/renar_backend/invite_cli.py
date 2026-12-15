#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:24.071866
Revised: 2026/12/10 02:51:24.071866

Registration invite codes, run on the server host (over SSH on prod): the
same functions as the admin panel's Invite Codes page (invite_codes.py),
with ``shell`` as the code's maker.

``uv run invite-create [--max-uses N] [--expires WHEN]`` makes a code and
prints it (unlimited uses and no expiry by default; WHEN is an ISO 8601 date
or time, UTC unless it carries an offset). ``invite-list`` shows every code.
``invite-revoke <code>`` stops a code, ``invite-restore`` undoes that,
``invite-reset-uses`` sets its use count back to 0, ``invite-restore-expiry
<code> [--expires WHEN]`` gives an expired code a new expiry (none without
--expires) and no uses, and ``invite-delete <code>`` removes it for good
after the code is typed again (``--yes`` for scripts). Logs name a code by
its id, never the code itself.
"""

import argparse
import logging

from sqlalchemy.orm import Session

from . import cli_support as cli
from .models import InviteCode
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


def _invite(db: Session, code: str) -> InviteCode:
    invite = db.query(InviteCode).filter(InviteCode.code == code).one_or_none()
    if invite is None:
        raise ActionRefused(404, "no invite code is that one")
    return invite


def _code_parser(prog: str, description: str) -> argparse.ArgumentParser:
    parser = cli.parser(prog, description)
    parser.add_argument("code")
    return parser


def _describe(invite: InviteCode) -> str:
    uses = f"{invite.uses}/{invite.max_uses}" if invite.max_uses else f"{invite.uses}/unlimited"
    expires = f"{invite.expires_at:%Y-%m-%d %H:%M} UTC" if invite.expires_at else "never"
    state = "revoked" if invite.revoked else "active"
    return f"{invite.code}  id {invite.id}  {state}  uses {uses}  expires {expires}"


def create_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    parser = cli.parser("invite-create", "Make a registration invite code.")
    parser.add_argument("--max-uses", help="how many accounts it can make (unlimited by default)")
    parser.add_argument("--expires", help="when it stops working, ISO 8601 (never by default)")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        invite = invite_codes.create(db, args.max_uses, args.expires, admin=cli.SHELL)
        _log.info("admin=%s generated invite id=%s", cli.SHELL, invite.id)
        return _describe(invite)

    return cli.run("invite-create", act)


def list_main(argv: list[str] | None = None) -> int:
    cli.parser("invite-list", "List the registration invite codes.").parse_args(argv)

    def act(db: Session) -> str:
        invites = db.query(InviteCode).order_by(InviteCode.created_at.desc(), InviteCode.id.desc()).all()
        return "\n".join(map(_describe, invites)) or "No invite codes yet. Make one with: uv run invite-create"

    return cli.run("invite-list", act)


def revoke_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    args = _code_parser("invite-revoke", "Stop an invite code from working.").parse_args(argv)

    def act(db: Session) -> str:
        invite = _invite(db, args.code)
        invite_codes.revoke(db, invite)
        _log.info("admin=%s revoked invite id=%s", cli.SHELL, invite.id)
        return _describe(invite)

    return cli.run("invite-revoke", act)


def restore_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    args = _code_parser("invite-restore", "Undo the revoke of an invite code.").parse_args(argv)

    def act(db: Session) -> str:
        invite = _invite(db, args.code)
        invite_codes.restore(db, invite)
        _log.info("admin=%s restored invite id=%s", cli.SHELL, invite.id)
        return _describe(invite)

    return cli.run("invite-restore", act)


def restore_expiry_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    parser = _code_parser("invite-restore-expiry", "Give an expired invite code a new expiry and no uses.")
    parser.add_argument("--expires", help="the new expiry, ISO 8601 (never by default)")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        invite = _invite(db, args.code)
        expires = invite_codes.restore_expiry(db, invite, args.expires)
        _log.info("admin=%s restored expired invite id=%s new_expires=%s", cli.SHELL, invite.id, expires)
        return _describe(invite)

    return cli.run("invite-restore-expiry", act)


def reset_uses_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    args = _code_parser("invite-reset-uses", "Set an invite code's use count back to 0.").parse_args(argv)

    def act(db: Session) -> str:
        invite = _invite(db, args.code)
        invite_codes.reset_uses(db, invite)
        _log.info("admin=%s reset uses on invite id=%s", cli.SHELL, invite.id)
        return _describe(invite)

    return cli.run("invite-reset-uses", act)


def delete_main(argv: list[str] | None = None) -> int:
    from . import invite_codes

    parser = _code_parser("invite-delete", "Remove an invite code for good.")
    cli.add_yes(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        invite = _invite(db, args.code)
        invite_id = invite.id
        cli.confirm(invite.code, what="code", yes=args.yes)
        invite_codes.delete(db, invite)
        _log.info("admin=%s deleted invite id=%s", cli.SHELL, invite_id)
        return f"Deleted invite code id {invite_id}."

    return cli.run("invite-delete", act)


create = cli.entry(create_main)
list_invites = cli.entry(list_main)
revoke = cli.entry(revoke_main)
restore = cli.entry(restore_main)
restore_expiry = cli.entry(restore_expiry_main)
reset_uses = cli.entry(reset_uses_main)
delete = cli.entry(delete_main)
