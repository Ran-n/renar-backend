#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:48.472991
Revised: 2026/12/23 15:00:48.126695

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
from .store import award_silently

_log = logging.getLogger("renar_backend.badges")


def backfill(db: Session, user_ids: list[int]) -> Counter[str]:
    """How many tiers each badge gained. Commits per user."""
    added: Counter[str] = Counter()
    for user_id in user_ids:
        added.update(award.badge.code for award in evaluate(db, user_id, award_silently))
    _log.info("badge backfill: %s accounts, %s tiers added", len(user_ids), added.total())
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
