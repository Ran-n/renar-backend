#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.680452
Revised: 2026/12/06 21:49:28.689950

Admin command-line tools, run on the server host (over SSH on prod).

``uv run admin-unban <ip>`` lifts every ban on an IP (permanent ban row and
strike/temp-ban row), e.g. after locking yourself out of the panel with
failed sign-ins. Bans are also cached in the running server's memory, so
restart it afterwards (``sudo systemctl restart renar-backend`` on prod).

``uv run admin-grant <username> admin|moderator`` gives a renar account a
role in the admin panel (or changes it), ``uv run admin-revoke <username>``
takes it away and ``uv run admin-list`` shows who has one.
``uv run admin-reset-totp <username>`` clears an account's authenticator (a
lost phone): it sets one up again at its next sign-in. Each refuses with
a one-line reason and exit code 1: an unknown username, a banned account,
one pending deletion, or a change that would leave no ``admin``.
Making the account itself is ``uv run user-create`` (user_cli.py).

Output goes through ``sys.stdout.write``: it is the command's result, not a
log line. Errors go through ``logging``.
"""

import argparse
import ipaddress
import logging
import sys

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

    from .database import SessionLocal
    from .models import BannedIP, Strike

    with SessionLocal() as db:
        permabans = db.query(BannedIP).filter(BannedIP.ip == ip).delete()
        strikes = db.query(Strike).filter(Strike.ip == ip).delete()
        db.commit()
    if not permabans and not strikes:
        sys.stdout.write(f"{ip} has no ban or strike recorded.\n")
        return 0
    sys.stdout.write(
        f"Lifted {permabans} permanent ban(s) and {strikes} strike record(s) for {ip}.\n"
        "Restart the server so it forgets its in-memory copy of the ban "
        "(prod: sudo systemctl restart renar-backend).\n"
    )
    return 0


def _role_change(change, argv_parser: argparse.ArgumentParser, argv: list[str] | None) -> int:
    """Run one role change from the shell: its result on stdout, a refusal on
    stderr with exit code 1."""
    from .database import SessionLocal
    from .users.admin_accounts import AdminAccountError

    args = argv_parser.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    with SessionLocal() as db:
        try:
            result = change(db, args)
        except AdminAccountError as exc:
            sys.stderr.write(f"{argv_parser.prog}: {exc}\n")
            return 1
    sys.stdout.write(f"{result}\n")
    return 0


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
    from .users import admin_enrol

    parser = argparse.ArgumentParser(
        prog="admin-reset-totp", description="Clear an admin account's authenticator (a lost phone)."
    )
    parser.add_argument("username")
    return _role_change(lambda db, a: admin_enrol.reset_authenticator(db, a.username), parser, argv)


def list_main(argv: list[str] | None = None) -> int:
    from .database import SessionLocal
    from .users import admin_accounts

    argparse.ArgumentParser(prog="admin-list", description="List the accounts with an admin panel role.").parse_args(
        argv
    )
    with SessionLocal() as db:
        rows = admin_accounts.listing(db)
    if not rows:
        sys.stdout.write("No account has an admin role. Grant one with: uv run admin-grant <username> admin\n")
        return 0
    width = max(len(row.username) for row in rows)
    for row in rows:
        sys.stdout.write(f"{row.username:<{width}}  {row.role:<9}  since {row.granted_at:%Y-%m-%d %H:%M} UTC\n")
    return 0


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
