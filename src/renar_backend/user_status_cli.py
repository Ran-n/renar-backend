#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.883530
Revised: 2026/12/10 02:51:23.883530

Commands for an account's badges, run on the server host (over SSH on prod):
the same functions as the buttons on the admin panel's user page
(users/account_admin.py).

``uv run user-verify <username>`` gives the verified badge,
``user-unverify`` takes it away and ``user-verify-deny`` turns down a
request for it. ``user-premium <username> --days N | --until YYYY-MM-DD |
--forever | --revoke`` gives premium time (days are added to time still
running) or takes it away. An unknown name or a date not in the future exits
1 with the reason.
"""

import argparse
import logging
from datetime import date

from sqlalchemy.orm import Session

from . import cli_support as cli

_log = logging.getLogger(__name__)


def _badge_command(prog: str, description: str, change) -> argparse.ArgumentParser:
    """A command taking one username; ``change(db, user)`` returns the result."""
    parser = cli.parser(prog, description)
    parser.add_argument("username")
    parser.set_defaults(change=change)
    return parser


def _run_badge(parser: argparse.ArgumentParser, argv: list[str] | None) -> int:
    args = parser.parse_args(argv)
    return cli.run(parser.prog, lambda db: args.change(db, cli.user_named(db, args.username)))


def verify_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    def change(db: Session, user) -> str:
        account_admin.verify(db, user)
        _log.info("admin=%s verified user id=%s", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) is verified."

    return _run_badge(_badge_command("user-verify", "Give an account the verified badge.", change), argv)


def unverify_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    def change(db: Session, user) -> str:
        account_admin.unverify(db, user)
        _log.info("admin=%s unverified user id=%s", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) is no longer verified."

    return _run_badge(_badge_command("user-unverify", "Take an account's verified badge away.", change), argv)


def verify_deny_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    def change(db: Session, user) -> str:
        account_admin.deny_verification(db, user)
        _log.info("admin=%s denied verification request for user id=%s", cli.SHELL, user.id)
        return f"Turned down the verification request of {user.username!r} (id {user.id})."

    return _run_badge(_badge_command("user-verify-deny", "Turn down an account's verification request.", change), argv)


def _premium_parser() -> argparse.ArgumentParser:
    parser = cli.parser("user-premium", "Give an account premium time, or take it away.")
    parser.add_argument("username")
    grant = parser.add_mutually_exclusive_group(required=True)
    grant.add_argument("--days", type=int, help="add this many days")
    grant.add_argument("--until", type=date.fromisoformat, help="until this date (YYYY-MM-DD)")
    grant.add_argument("--forever", action="store_true", help="for good")
    grant.add_argument("--revoke", action="store_true", help="take premium away")
    return parser


def premium_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    args = _premium_parser().parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        if args.revoke:
            account_admin.revoke_premium(db, user)
            _log.info("admin=%s revoked premium for user id=%s", cli.SHELL, user.id)
            return f"{user.username!r} (id {user.id}) has no premium."
        grant = account_admin.PremiumGrant(days=args.days, until_date=args.until, forever=args.forever)
        until = account_admin.grant_premium(db, user, grant)
        _log.info("admin=%s granted premium to user id=%s (until %s)", cli.SHELL, user.id, until.isoformat())
        if until >= account_admin.PREMIUM_FOREVER:
            return f"{user.username!r} (id {user.id}) has premium forever."
        return f"{user.username!r} (id {user.id}) has premium until {until:%Y-%m-%d %H:%M} UTC."

    return cli.run("user-premium", act)


verify = cli.entry(verify_main)
unverify = cli.entry(unverify_main)
verify_deny = cli.entry(verify_deny_main)
premium = cli.entry(premium_main)
