#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:33:23.648332
Revised: 2026/12/14 04:33:23.648332


moderation reporter mail

Two changes for moderation. A reply removed with the comment it answers gets
the reason ``parent_removed`` (not a breach, so no moderator can pick it).
And each reporter told the outcome of a decision gets a row with the status of
that one e-mail, so a failed one can be sent again without re-sending the
others (``moderation_decision_reporters``). Decisions recorded before this
have no such rows, so their reporters can't be retried.

Postgres can't drop an enum value, so the downgrade rebuilds the reason type;
the decisions that use the new reason go with it. The mail status type is the
existing one, reused without being created again.

Revision ID: 3c6a0e8f41b9
Revises: d5d8c47c1d0b
Create Date: 2026-12-14 04:20:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "3c6a0e8f41b9"
down_revision: str | Sequence[str] | None = "d5d8c47c1d0b"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_OLD_REASONS = (
    "illegal_content",
    "no_rights",
    "harassment",
    "hate_or_violence",
    "child_sexual_content",
    "spam",
    "circumvention",
    "scraping",
    "disruption",
    "no_breach",
)


def upgrade() -> None:
    """Upgrade schema."""
    op.execute("ALTER TYPE moderationreason ADD VALUE IF NOT EXISTS 'parent_removed'")
    op.create_table(
        "moderation_decision_reporters",
        sa.Column("id", sa.Integer(), nullable=False),
        sa.Column("decision_id", sa.Integer(), nullable=False),
        sa.Column("reporter_id", sa.Integer(), nullable=False),
        sa.Column(
            "email_status",
            postgresql.ENUM(name="mailstatus", create_type=False),
            nullable=False,
        ),
        sa.ForeignKeyConstraint(["decision_id"], ["moderation_decisions.id"], ondelete="CASCADE"),
        sa.ForeignKeyConstraint(["reporter_id"], ["users.id"], ondelete="CASCADE"),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("decision_id", "reporter_id", name="uq_decision_reporter"),
    )
    op.create_index("ix_moderation_decision_reporters_decision_id", "moderation_decision_reporters", ["decision_id"])
    op.create_index("ix_moderation_decision_reporters_reporter_id", "moderation_decision_reporters", ["reporter_id"])


def downgrade() -> None:
    """Downgrade schema."""
    values = ", ".join(f"'{reason}'" for reason in _OLD_REASONS)
    op.execute("DROP TABLE moderation_decision_reporters")  # its indexes and constraints go with it
    op.execute("DELETE FROM moderation_decisions WHERE reason = 'parent_removed'")
    op.execute("ALTER TYPE moderationreason RENAME TO moderationreason_old")
    op.execute(f"CREATE TYPE moderationreason AS ENUM ({values})")
    op.execute(
        "ALTER TABLE moderation_decisions ALTER COLUMN reason TYPE moderationreason"
        " USING reason::text::moderationreason"
    )
    op.execute("DROP TYPE moderationreason_old")
