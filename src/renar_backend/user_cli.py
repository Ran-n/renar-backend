#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/06 21:49:33.860921
Revised: 2026/12/07 15:39:12.407952

Account command-line tools for the server's operator, run on the server host
(over SSH on prod).

``uv run user-create <username> <email>`` makes an account, with the
register form's rules but none of a stranger's gates (human check, invite,
closed registration, emailed code). It asks for the password twice on a
terminal, reads one line from stdin otherwise, or makes a random one with
``--generate-password`` and prints it once. A taken name or address, or a
detail the form would refuse, exits 1 with the reason.

Output goes through ``sys.stdout.write``: it is the command's result, not a
log line. A refusal is one line on stderr.
"""

import argparse
import getpass
import logging
import secrets
import sys

_GENERATED_PASSWORD_BYTES = 18  # 24 URL-safe characters


class _PasswordMismatch(Exception):
    pass


def _read_password() -> str:
    """The password typed twice on a terminal, or one line from stdin (scripts)."""
    if not sys.stdin.isatty():
        return sys.stdin.readline().rstrip("\r\n")
    password = getpass.getpass("Password: ")
    if getpass.getpass("Password again: ") != password:
        raise _PasswordMismatch
    return password


def create_main(argv: list[str] | None = None) -> int:
    from .database import SessionLocal
    from .users.registration import AccountRefused, create_for_operator

    parser = argparse.ArgumentParser(prog="user-create", description="Make an account, as the server's operator.")
    parser.add_argument("username")
    parser.add_argument("email")
    parser.add_argument("--generate-password", action="store_true", help="make a random password and print it once")
    args = parser.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    try:
        password = secrets.token_urlsafe(_GENERATED_PASSWORD_BYTES) if args.generate_password else _read_password()
    except _PasswordMismatch:
        sys.stderr.write("user-create: the two passwords differ\n")
        return 1
    with SessionLocal() as db:
        try:
            user = create_for_operator(db, args.username, args.email, password=password)
        except AccountRefused as exc:
            sys.stderr.write(f"user-create: {exc}\n")
            return 1
    sys.stdout.write(f"Created account {user.username!r} (id {user.id}).\n")
    if args.generate_password:
        sys.stdout.write(f"Password: {password}\nSave it now: it is not shown again.\n")
    return 0


def create() -> None:
    raise SystemExit(create_main())
