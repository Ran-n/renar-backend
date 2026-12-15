#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:24.200068
Revised: 2026/12/10 02:51:24.200068

The uploaded app releases the in-app updater serves, run on the server host
(over SSH on prod): the same functions as the admin panel's App Releases page
(app_releases.py).

``uv run app-release-list`` shows every release per platform, newest first,
with its id. ``app-release-delete <id>`` removes one and its file after the
id is typed again (``--yes`` for scripts). Uploading stays with renar-frontend's
``uv run build apk --split --publish``.
"""

import logging

from sqlalchemy.orm import Session

from . import cli_support as cli
from .models import AppRelease
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


def _describe(release: AppRelease) -> str:
    signed = "" if release.signature else "  unsigned"
    return (
        f"{release.platform}  {release.version}  id {release.id}  "
        f"{release.size_bytes / (1024 * 1024):.1f} MB  uploaded {release.uploaded_at:%Y-%m-%d %H:%M} UTC{signed}"
    )


def list_main(argv: list[str] | None = None) -> int:
    from . import app_releases

    cli.parser("app-release-list", "List the uploaded app releases.").parse_args(argv)

    def act(db: Session) -> str:
        grouped = app_releases.all_by_platform(db)
        lines = [_describe(release) for platform in sorted(grouped) for release in grouped[platform]]
        return "\n".join(lines) or "No releases uploaded yet."

    return cli.run("app-release-list", act)


def delete_main(argv: list[str] | None = None) -> int:
    from . import app_releases

    parser = cli.parser("app-release-delete", "Remove an uploaded app release and its file.")
    parser.add_argument("id", type=int)
    cli.add_yes(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        release = db.get(AppRelease, args.id)
        if release is None:
            raise ActionRefused(404, "No such release")
        described = _describe(release)
        cli.confirm(str(args.id), what="id", yes=args.yes)
        app_releases.delete(db, args.id)
        _log.info("admin=%s deleted app release %d", cli.SHELL, args.id)
        return f"Deleted {described}."

    return cli.run("app-release-delete", act)


list_releases = cli.entry(list_main)
delete = cli.entry(delete_main)
