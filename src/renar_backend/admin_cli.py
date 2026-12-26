#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.680452
Revised: 2026/12/26 00:42:09.076922

Admin command-line tools, run on the server host (over SSH on prod).

``uv run admin-unban <ip>`` lifts every ban on an IP (permanent ban row and
strike/temp-ban row), e.g. after locking yourself out of the panel with
failed sign-ins; the admin panel's Banned IPs page does the same
(users/ip_bans.py). Bans are also cached in the running server's memory, so
restart it afterwards (``sudo systemctl restart renar-backend`` on prod).

``uv run admin-grant <username> admin|moderator`` gives a renar account a
role in the admin panel (or changes it), ``uv run admin-revoke <username>``
takes it away and ``uv run admin-list`` shows who has one.
``uv run admin-reset-totp <username>`` clears any account's authenticator and
removes its paired phones (a lost phone), with a role or without: it signs in with the password alone
again, and an account with a role sets a new one up at its next sign-in, in
the panel or the app. The role and TOTP commands refuse with a one-line
reason on stderr and exit code 1: an unknown username, a grant to a banned
account or one pending deletion (a revoke or reset on one is allowed), a
change that would leave no ``admin``, or an account with no authenticator and
no paired phone. ``admin-unban`` exits 2 for an argument that
isn't an IP address, and 0 (saying nothing was banned) when the IP has no
record to lift.
Making the account itself is ``uv run user-create`` (user_cli.py).

Output goes through ``sys.stdout.write``: it is the command's result, not a
log line. Errors go through ``logging``.
"""

import argparse
import ipaddress
import logging

from . import cli_support
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


def unban_main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="admin-unban", description="Lift every ban on an IP address.")
    parser.add_argument("ip")
    args = parser.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    try:
        ip = str(ipaddress.ip_address(args.ip))
    except ValueError:
        _log.error("not an IP address: %r", args.ip)
        return 2

    return cli_support.run(parser.prog, lambda db: _lift(db, ip))


def _lift(db, ip: str) -> str:
    from .users import ip_bans

    permabans, strikes = ip_bans.lift(db, ip)
    if not permabans and not strikes:
        return f"{ip} has no ban or strike recorded."
    _log.info("admin=shell unbanned ip=%s (%d permanent ban(s), %d strike record(s))", ip, permabans, strikes)
    return (
        f"Lifted {permabans} permanent ban(s) and {strikes} strike record(s) for {ip}.\n"
        "Restart the server so it forgets its in-memory copy of the ban "
        "(prod: sudo systemctl restart renar-backend)."
    )


def _role_change(change, argv_parser: argparse.ArgumentParser, argv: list[str] | None) -> int:
    """Run one role change from the shell: its result on stdout, a refusal (or
    a database error) as one line on stderr with exit code 1."""
    args = argv_parser.parse_args(argv)
    return cli_support.run(argv_parser.prog, lambda db: _refusal_as_action(change, db, args))


def _refusal_as_action(change, db, args) -> str:
    from .users.admin_accounts import AdminAccountError

    try:
        return change(db, args)
    except AdminAccountError as exc:
        _log.debug("role change refused: %s", exc)  # the stderr line is the report
        raise ActionRefused(409, str(exc)) from exc


def grant_main(argv: list[str] | None = None) -> int:
    from .models import AdminRole
    from .users import admin_accounts

    parser = argparse.ArgumentParser(prog="admin-grant", description="Give an account a role in the admin panel.")
    parser.add_argument("username")
    parser.add_argument("role", choices=[role.value for role in AdminRole])
    return _role_change(lambda db, a: admin_accounts.grant(db, a.username, AdminRole(a.role)), parser, argv)


def revoke_main(argv: list[str] | None = None) -> int:
    from .users import admin_accounts

    parser = argparse.ArgumentParser(prog="admin-revoke", description="Take an account's admin panel role away.")
    parser.add_argument("username")
    return _role_change(lambda db, a: admin_accounts.revoke(db, a.username), parser, argv)


def reset_totp_main(argv: list[str] | None = None) -> int:
    from .users import authenticator

    parser = argparse.ArgumentParser(
        prog="admin-reset-totp",
        description="Clear an account's authenticator and paired phones (a lost phone), with a role or not.",
    )
    parser.add_argument("username")
    return _role_change(lambda db, a: authenticator.reset_authenticator(db, a.username), parser, argv)


def list_main(argv: list[str] | None = None) -> int:
    argparse.ArgumentParser(prog="admin-list", description="List the accounts with an admin panel role.").parse_args(
        argv
    )
    return cli_support.run("admin-list", _listing)


def _listing(db) -> str:
    from .users import admin_accounts

    rows = admin_accounts.listing(db)
    if not rows:
        return "No account has an admin role. Grant one with: uv run admin-grant <username> admin"
    width = max(len(row.username) for row in rows)
    return "\n".join(
        f"{row.username:<{width}}  {row.role:<9}  since {row.granted_at:%Y-%m-%d %H:%M} UTC" for row in rows
    )


def unban() -> None:
    raise SystemExit(unban_main())


def grant() -> None:
    raise SystemExit(grant_main())


def revoke() -> None:
    raise SystemExit(revoke_main())


def list_admins() -> None:
    raise SystemExit(list_main())


def reset_totp() -> None:
    raise SystemExit(reset_totp_main())
