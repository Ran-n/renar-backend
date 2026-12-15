#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.941049
Revised: 2026/12/10 02:51:23.941049

Moderation measures on a whole account, run on the server host (over SSH on
prod): the same functions as the admin panel's buttons
(moderation/account_measures.py), with ``shell`` as the moderator.

``uv run user-ban <username> --reason <rule> [--details …]`` suspends the
account and e-mails the reasons, ``user-unban`` lifts it.
``user-review-unwhitelist <username>`` takes the right to post reviews away
(``--reason`` makes it a moderation measure, e-mailed),
``user-review-whitelist`` gives it back. The e-mails are sent before the
command exits. An unknown name exits 1 with the reason.
"""

import logging

from sqlalchemy.orm import Session

from . import cli_support as cli

_log = logging.getLogger(__name__)


def ban_main(argv: list[str] | None = None) -> int:
    from .moderation import account_measures

    parser = cli.parser("user-ban", "Suspend an account and e-mail it the reasons.")
    parser.add_argument("username")
    cli.add_measure_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        account_measures.ban(db, user, cli.ruling(args), background_tasks=cli.RunNow())
        _log.info("admin=%s banned user id=%s", cli.SHELL, user.id)
        return f"Banned {user.username!r} (id {user.id})."

    return cli.run("user-ban", act)


def unban_main(argv: list[str] | None = None) -> int:
    from .moderation import account_measures

    parser = cli.parser("user-unban", "Lift an account's suspension.")
    parser.add_argument("username")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        account_measures.unban(db, user)
        _log.info("admin=%s unbanned user id=%s", cli.SHELL, user.id)
        return f"Unbanned {user.username!r} (id {user.id})."

    return cli.run("user-unban", act)


def review_whitelist_main(argv: list[str] | None = None) -> int:
    from .moderation import account_measures

    parser = cli.parser("user-review-whitelist", "Let an account post reviews.")
    parser.add_argument("username")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        account_measures.whitelist_review(db, user)
        _log.info("admin=%s added user id=%s to reviewer whitelist", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) may post reviews."

    return cli.run("user-review-whitelist", act)


def review_unwhitelist_main(argv: list[str] | None = None) -> int:
    from .moderation import account_measures

    parser = cli.parser("user-review-unwhitelist", "Take an account's right to post reviews away.")
    parser.add_argument("username")
    cli.add_optional_measure_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        account_measures.unwhitelist_review(db, user, cli.ruling(args), background_tasks=cli.RunNow())
        _log.info("admin=%s removed user id=%s from reviewer whitelist", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) may no longer post reviews."

    return cli.run("user-review-unwhitelist", act)


ban = cli.entry(ban_main)
unban = cli.entry(unban_main)
review_whitelist = cli.entry(review_whitelist_main)
review_unwhitelist = cli.entry(review_unwhitelist_main)
