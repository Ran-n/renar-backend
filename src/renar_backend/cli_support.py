#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.820045
Revised: 2026/12/14 04:38:31.632935

What every server admin command shares (user_cli.py, user_status_cli.py,
moderation_cli.py, report_cli.py, invite_cli.py, site_cli.py): one session
per run, the result on stdout, a refusal as one line on stderr with exit 1
(argparse's usage errors exit 2), the acting moderator ``shell``, e-mails
sent before the command exits, the confirm prompt of a destructive command,
and a password typed twice, read from stdin, or generated.
"""

import argparse
import getpass
import logging
import secrets
import sys
from collections.abc import Callable

from sqlalchemy import select
from sqlalchemy.exc import IntegrityError, SQLAlchemyError
from sqlalchemy.orm import Session

from .models import User
from .moderation.reasons import BREACH_REASONS, NOT_MODERATION, Ruling
from .refusal import ActionRefused
from .users.username_key import username_key

_log = logging.getLogger(__name__)
# Who a command's moderation decisions and invite codes name as the actor.
SHELL = "shell"
_GENERATED_PASSWORD_BYTES = 18  # 24 URL-safe characters
_REASONS = [reason.value for reason in BREACH_REASONS]


class RunNow:
    """FastAPI's BackgroundTasks for a command: each task runs at once, so the
    e-mails of a moderation decision are sent before the command exits."""

    def add_task(self, func: Callable, *args, **kwargs) -> None:
        func(*args, **kwargs)


def entry(main: Callable[[], int]) -> Callable[[], None]:
    """The ``[project.scripts]`` entry point of a command's ``main``."""

    def run() -> None:
        raise SystemExit(main())

    return run


def _first_line(exc: SQLAlchemyError) -> str:
    """The database's own message, its first line; the exception's name when it has none."""
    lines = str(getattr(exc, "orig", None) or exc).splitlines()
    return lines[0] if lines else type(exc).__name__


def _log_database_refusal(prog: str, exc: SQLAlchemyError) -> None:
    """Log a refused write by its constraint name: the error's own text repeats the refused values.
    DEBUG: a command's log goes to the same stderr as the one line ``run`` writes, so at a
    higher level the refusal would print twice."""
    if isinstance(exc, IntegrityError):
        from .database import constraint_failure

        _log.debug("%s: the database refused the write: %s", prog, constraint_failure(exc))
    else:
        _log.debug("%s: database error: %s", prog, type(exc).__name__)


def run(prog: str, action: Callable[[Session], str]) -> int:
    """Run ``action`` in one session: its result on stdout and exit 0, or a
    refusal as one line on stderr and exit 1. A database error is one such line
    too, never a traceback: what the database said, and what it left committed."""
    from .database import SessionLocal

    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    with SessionLocal() as db:
        try:
            result = action(db)
        except ActionRefused as exc:
            _log.debug("%s: command refused: %s", prog, exc)  # the stderr line below is the report
            sys.stderr.write(f"{prog}: {exc}\n")
            return 1
        except SQLAlchemyError as exc:
            _log_database_refusal(prog, exc)
            sys.stderr.write(
                f"{prog}: the database refused it: {_first_line(exc)}. Anything committed before that point stays.\n"
            )
            return 1
    sys.stdout.write(f"{result}\n")
    return 0


def parser(prog: str, description: str) -> argparse.ArgumentParser:
    return argparse.ArgumentParser(prog=prog, description=description)


def user_named(db: Session, username: str) -> User:
    """The account called ``username`` (any case or look-alike spelling)."""
    user = db.scalar(select(User).where(User.username_key == username_key(username)))
    if user is None:
        raise ActionRefused(404, f"no account is called {username!r}")
    return user


def add_measure_args(command: argparse.ArgumentParser) -> None:
    """A required breach reason and the facts for the user."""
    command.add_argument("--reason", required=True, choices=_REASONS, help="the rule it breaks")
    command.add_argument("--details", default="", help="the facts, for the user's e-mail")


def add_optional_measure_args(command: argparse.ArgumentParser) -> None:
    """As add_measure_args, for an action that can also be routine work:
    without --reason it is not a moderation measure."""
    command.add_argument("--reason", default=NOT_MODERATION, choices=_REASONS, help="make it a moderation measure")
    command.add_argument("--details", default="", help="the facts, for the user's e-mail")


def ruling(args: argparse.Namespace) -> Ruling:
    """The command's decision, taken by ``shell``."""
    return Ruling(moderator=SHELL, reason=args.reason, details=args.details)


def add_yes(command: argparse.ArgumentParser) -> None:
    command.add_argument("--yes", action="store_true", help="don't ask to confirm (for scripts)")


def confirm(expected: str, *, what: str, yes: bool) -> None:
    """Ask for ``expected`` to be typed on the terminal; refused when it
    isn't, or when there's no terminal and no --yes."""
    if yes:
        return
    if not sys.stdin.isatty():
        raise ActionRefused(400, "no terminal to confirm on; add --yes to run it from a script")
    sys.stderr.write(f"Type the {what} to confirm: ")
    sys.stderr.flush()
    if sys.stdin.readline().strip() != expected:
        raise ActionRefused(400, f"the {what} typed doesn't match; nothing changed")


def add_password_args(command: argparse.ArgumentParser) -> None:
    command.add_argument("--generate-password", action="store_true", help="make a random password and print it once")


def read_password(args: argparse.Namespace) -> str:
    """A random one with --generate-password; otherwise typed twice on a
    terminal, or one line from stdin (scripts)."""
    if args.generate_password:
        return secrets.token_urlsafe(_GENERATED_PASSWORD_BYTES)
    if not sys.stdin.isatty():
        return sys.stdin.readline().rstrip("\r\n")
    password = getpass.getpass("Password: ")
    if getpass.getpass("Password again: ") != password:
        raise ActionRefused(422, "the two passwords differ")
    return password


def generated_note(args: argparse.Namespace, password: str) -> str:
    """The lines that show a generated password once; empty otherwise."""
    if not args.generate_password:
        return ""
    return f"\nPassword: {password}\nSave it now: it is not shown again."
