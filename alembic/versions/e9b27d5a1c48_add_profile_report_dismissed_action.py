#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:07.593637
Revised: 2026/11/25 09:29:34.188890

add the profile_report_dismissed moderation action

Dismissing the reports on a profile is a recorded decision, like dismissing
the ones on a comment or a review. Postgres can't drop an enum value, so the
downgrade rebuilds the type; the decisions that use the value go with it.

Revision ID: e9b27d5a1c48
Revises: c4f1a8d2e6b3
Create Date: 2026-11-25 00:00:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "e9b27d5a1c48"
down_revision: str | Sequence[str] | None = "c4f1a8d2e6b3"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_OLD_ACTIONS = (
    "comment_removed",
    "review_removed",
    "account_suspended",
    "account_closed",
    "username_reset",
    "review_rights_withdrawn",
    "comment_report_dismissed",
    "review_report_dismissed",
)


def upgrade() -> None:
    """Upgrade schema."""
    op.execute("ALTER TYPE moderationaction ADD VALUE IF NOT EXISTS 'profile_report_dismissed'")


def downgrade() -> None:
    """Downgrade schema."""
    values = ", ".join(f"'{action}'" for action in _OLD_ACTIONS)
    op.execute("DELETE FROM moderation_decisions WHERE action = 'profile_report_dismissed'")
    op.execute("ALTER TYPE moderationaction RENAME TO moderationaction_old")
    op.execute(f"CREATE TYPE moderationaction AS ENUM ({values})")
    op.execute(
        "ALTER TABLE moderation_decisions ALTER COLUMN action TYPE moderationaction"
        " USING action::text::moderationaction"
    )
    op.execute("DROP TYPE moderationaction_old")
