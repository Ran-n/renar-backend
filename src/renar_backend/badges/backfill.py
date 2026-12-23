#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:48.472991
Revised: 2026/12/23 18:34:39.321116

``uv run badge-backfill``: award the badges people had already earned when
badges arrived, or after a rule changed. They land on the shelf with their real
dates, already seen, with no notification. Safe to run again.
"""

import logging
from collections import Counter

from sqlalchemy import select
from sqlalchemy.orm import Session

from .. import cli_support as cli
from ..models import User
from ..refusal import ActionRefused
from .hooks import evaluate

_log = logging.getLogger("renar_backend.badges")


def backfill(db: Session, user_ids: list[int]) -> Counter[str]:
    """How many tiers each badge gained. Commits per user: one that fails is
    logged and the rest still get theirs, then the command is refused."""
    added: Counter[str] = Counter()
    failed: list[int] = []
    for user_id in user_ids:
        try:
            added.update(award.badge.code for award in evaluate(db, user_id, silent=True))
        except Exception:
            db.rollback()
            _log.exception("badge backfill: user=%s failed", user_id)
            failed.append(user_id)
    _log.info("badge backfill: %s accounts, %s tiers added", len(user_ids) - len(failed), added.total())
    if failed:
        ids = ", ".join(map(str, failed))
        raise ActionRefused(500, f"{len(failed)} of {len(user_ids)} accounts failed (ids {ids}); the others are done")
    return added


def _targets(db: Session, only: int | None) -> list[int]:
    if only is None:
        return list(db.scalars(select(User.id).order_by(User.id)))
    if db.get(User, only) is None:
        raise ActionRefused(404, f"no account has the id {only}")
    return [only]


def main(argv: list[str] | None = None) -> int:
    parser = cli.parser("badge-backfill", "Award the badges already earned by the watches in the database.")
    parser.add_argument("--user", type=int, help="only this account id")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        added = backfill(db, _targets(db, args.user))
        return "\n".join(f"{code}: {n}" for code, n in sorted(added.items())) or "No new badges."

    return cli.run("badge-backfill", act)


run = cli.entry(main)
