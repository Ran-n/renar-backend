#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/06 21:49:33.860921
Revised: 2026/12/22 17:53:27.457293

Account command-line tools for the server's operator, run on the server host
(over SSH on prod). Each calls the function the admin panel's button calls.

``uv run user-create <username> <email>`` makes an account, with the
register form's rules but none of a stranger's gates (human check, invite,
closed registration, emailed code). ``user-password <username>`` sets a new
one. Both ask for the password twice on a terminal, read one line from stdin
otherwise, or make a random one with ``--generate-password`` and print it
once. ``user-edit <username> [--username …] [--email …]`` renames or
readdresses an account (``--reason`` makes a rename a moderation measure),
``user-delete <username>`` deletes it and all its data after the username is
typed again (``--yes`` for scripts), ``user-cancel-deletion`` stops a
pending self-deletion and ``user-reset-onboarding`` shows the welcome
screens again. ``user-list`` shows every account with what it holds
(``--unused`` only those with nothing and no role, the test accounts to
tidy). A refusal (an unknown name, a detail the form would refuse, the last
admin) exits 1 with the reason.

Output goes through ``sys.stdout.write``: it is the command's result, not a
log line. A refusal is one line on stderr.
"""

import logging

from sqlalchemy.orm import Session

from . import cli_support as cli
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


def create_main(argv: list[str] | None = None) -> int:
    from .users.registration import AccountRefused, create_for_operator

    parser = cli.parser("user-create", "Make an account, as the server's operator.")
    parser.add_argument("username")
    parser.add_argument("email")
    cli.add_password_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        password = cli.read_password(args)
        try:
            user = create_for_operator(db, args.username, args.email, password=password)
        except AccountRefused as exc:
            raise ActionRefused(422, str(exc)) from exc
        return f"Created account {user.username!r} (id {user.id})." + cli.generated_note(args, password)

    return cli.run("user-create", act)


def password_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    parser = cli.parser("user-password", "Set a new password for an account.")
    parser.add_argument("username")
    cli.add_password_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        password = cli.read_password(args)
        account_admin.set_password(db, user, password)
        _log.info("admin=%s reset password for user id=%s", cli.SHELL, user.id)
        return f"Set a new password for {user.username!r} (id {user.id})." + cli.generated_note(args, password)

    return cli.run("user-password", act)


def edit_main(argv: list[str] | None = None) -> int:
    from .users import account_edit

    parser = cli.parser("user-edit", "Change an account's username or e-mail address.")
    parser.add_argument("username")
    parser.add_argument("--username", dest="new_username", help="the new username")
    parser.add_argument("--email", dest="new_email", help="the new e-mail address")
    cli.add_optional_measure_args(parser)
    args = parser.parse_args(argv)
    if args.new_username is None and args.new_email is None:
        parser.error("give --username, --email or both")

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        change = account_edit.AccountEdit(args.new_username, args.new_email, cli.ruling(args))
        account_edit.edit(db, user, change, background_tasks=cli.RunNow())
        _log.info("admin=%s edited user id=%s (username/email)", cli.SHELL, user.id)
        return f"Account id {user.id} is now {user.username!r} <{user.email}>."

    return cli.run("user-edit", act)


def delete_main(argv: list[str] | None = None) -> int:
    from .moderation import account_measures

    parser = cli.parser("user-delete", "Delete an account and all its data.")
    parser.add_argument("username")
    cli.add_optional_measure_args(parser)
    cli.add_yes(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        user_id, name = user.id, user.username
        cli.confirm(name, what="username", yes=args.yes)
        account_measures.delete_account(db, user, cli.ruling(args), background_tasks=cli.RunNow())
        _log.info("admin=%s deleted user id=%s", cli.SHELL, user_id)
        return f"Deleted account {name!r} (id {user_id}) and all its data."

    return cli.run("user-delete", act)


def cancel_deletion_main(argv: list[str] | None = None) -> int:
    from .users import accounts

    parser = cli.parser("user-cancel-deletion", "Stop an account's pending deletion.")
    parser.add_argument("username")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        accounts.cancel_deletion(user, db)
        _log.info("admin=%s cancelled pending deletion for user id=%s", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) is no longer to be deleted."

    return cli.run("user-cancel-deletion", act)


def reset_onboarding_main(argv: list[str] | None = None) -> int:
    from .users import account_admin

    parser = cli.parser("user-reset-onboarding", "Show an account the welcome screens again.")
    parser.add_argument("username")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        account_admin.reset_onboarding(db, user)
        _log.info("admin=%s reset onboarding for user id=%s", cli.SHELL, user.id)
        return f"{user.username!r} (id {user.id}) sees the welcome screens at the next start."

    return cli.run("user-reset-onboarding", act)


def list_main(argv: list[str] | None = None) -> int:
    parser = cli.parser("user-list", "List every account with its activity.")
    parser.add_argument(
        "--unused", action="store_true", help="only accounts with no title, review, comment or list and no role"
    )
    args = parser.parse_args(argv)
    return cli.run("user-list", lambda db: _listing(db, unused_only=args.unused))


def _flags(row) -> str:
    marks = [row.role or "", "" if row.email_confirmed else "unconfirmed", "banned" if row.banned else ""]
    marks.append("deleting" if row.deletion_pending else "")
    return " ".join(mark for mark in marks if mark)


def _listing(db: Session, *, unused_only: bool) -> str:
    from .users import account_listing

    rows = [row for row in account_listing.listing(db) if row.unused or not unused_only]
    if not rows:
        return "No unused account." if unused_only else "No account."
    width = max(8, *(len(row.username) for row in rows))
    head = f"{'id':>6}  {'username':<{width}}  created     active      titles reviews comments lists logins  flags"
    lines = [head]
    for row in rows:
        active = f"{row.last_active_at:%Y-%m-%d}" if row.last_active_at else "never"
        lines.append(
            f"{row.id:>6}  {row.username:<{width}}  {row.created_at:%Y-%m-%d}  {active:<10}  "
            f"{row.titles:>6} {row.reviews:>7} {row.comments:>8} {row.lists:>5} {row.logins:>6}  {_flags(row)}".rstrip()
        )
    return "\n".join(lines)


create = cli.entry(create_main)
password = cli.entry(password_main)
edit = cli.entry(edit_main)
delete = cli.entry(delete_main)
cancel_deletion = cli.entry(cancel_deletion_main)
reset_onboarding = cli.entry(reset_onboarding_main)
list_users = cli.entry(list_main)
