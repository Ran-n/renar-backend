#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:07:54.875246
Revised: 2026/12/23 13:07:54.875246

The closed-test testers, run on the server host (over SSH on prod): who gets
lifetime premium and the tester mark (users/testers.py).

``uv run tester-add <e-mail>...`` lists addresses: each gets the perks when an
account proves it owns the address, or at once if one already has.
``tester-list`` shows who has the perks and which addresses still wait.
``tester-remove <e-mail>`` takes an address off the list, or the mark off its
account. An address is shown on the terminal, never written to a log.
"""

import argparse
import logging

from pydantic import EmailStr, TypeAdapter, ValidationError
from sqlalchemy.orm import Session

from . import cli_support as cli
from .refusal import ActionRefused

_log = logging.getLogger(__name__)
_EMAIL = TypeAdapter(EmailStr)


def _valid(address: str) -> str:
    try:
        return _EMAIL.validate_python(address.strip())
    except ValidationError as exc:
        _log.debug("tester address refused: %s", type(exc).__name__)
        raise ActionRefused(422, f"{address!r} is not an e-mail address; nothing changed") from None


def _add_parser() -> argparse.ArgumentParser:
    parser = cli.parser("tester-add", "Give closed-test testers lifetime premium and the tester mark.")
    parser.add_argument("email", nargs="+", help="the address they sign up to Renar with")
    return parser


def add_main(argv: list[str] | None = None) -> int:
    from .users import testers

    args = _add_parser().parse_args(argv)

    def act(db: Session) -> str:
        addresses = [_valid(address) for address in args.email]  # all checked before any is added
        lines = [f"{address}: {testers.invite(db, address).value}" for address in addresses]
        _log.info("admin=%s added %s tester address(es)", cli.SHELL, len(lines))
        return "\n".join(lines)

    return cli.run("tester-add", act)


def list_main(argv: list[str] | None = None) -> int:
    from .users import testers

    cli.parser("tester-list", "List the testers and the addresses still waiting.").parse_args(argv)

    def act(db: Session) -> str:
        lines = [f"{user.email}  {user.username}  since {user.tester_since:%Y-%m-%d}" for user in testers.joined(db)]
        lines += [f"{row.email}  waiting since {row.created_at:%Y-%m-%d}" for row in testers.waiting(db)]
        return "\n".join(lines) or "No testers yet. Add one with: uv run tester-add <e-mail>"

    return cli.run("tester-list", act)


def remove_main(argv: list[str] | None = None) -> int:
    from .users import testers

    parser = cli.parser("tester-remove", "Take an address off the tester list, or the mark off its account.")
    parser.add_argument("email")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        if not testers.withdraw(db, args.email):
            raise ActionRefused(404, "no tester has that address")
        _log.info("admin=%s removed a tester address", cli.SHELL)
        return f"{args.email}: no longer a tester. Premium already given stays; user-premium --revoke takes it."

    return cli.run("tester-remove", act)


add = cli.entry(add_main)
list_testers = cli.entry(list_main)
remove = cli.entry(remove_main)
