#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:47.506055
Revised: 2026/12/23 15:00:45.481720

badges: the tiers earned, the daily streak, and the switches of the two premium extras

Revision ID: 6c1e8a3b5d92
Revises: 2f7b9c4d1e65
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "6c1e8a3b5d92"
down_revision: str | Sequence[str] | None = "2f7b9c4d1e65"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_SWITCHES = ("premium_badge_progress_enabled", "premium_badge_showcase_enabled")
_TIER_KEY = ("user_id", "badge_code", "title_id", "tier")


def _user_key(**kwargs) -> sa.Column:
    return sa.Column("user_id", sa.Integer(), sa.ForeignKey("users.id", ondelete="CASCADE"), nullable=False, **kwargs)


def upgrade() -> None:
    op.create_table(
        "user_badges",
        sa.Column("id", sa.Integer(), primary_key=True),
        _user_key(),
        sa.Column("badge_code", sa.String(40), nullable=False),
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), nullable=True),
        sa.Column("tier", sa.Integer(), nullable=False),
        sa.Column("earned_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("seen_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("showcase_position", sa.Integer(), nullable=True),
        sa.UniqueConstraint(*_TIER_KEY, name="uq_user_badge_tier", postgresql_nulls_not_distinct=True),
        sa.UniqueConstraint("user_id", "showcase_position", name="uq_user_badge_showcase"),
        sa.CheckConstraint("tier >= 1", name="ck_user_badge_tier"),
        sa.CheckConstraint("showcase_position BETWEEN 1 AND 6", name="ck_user_badge_showcase"),
    )
    op.create_index("ix_user_badges_title_id", "user_badges", ["title_id"])
    op.create_table(
        "user_streaks",
        _user_key(primary_key=True),
        sa.Column("last_day", sa.Date(), nullable=False),
        sa.Column("run_days", sa.Integer(), nullable=False),
        sa.Column("longest", sa.Integer(), nullable=False),
        sa.CheckConstraint("run_days >= 0", name="ck_user_streak_run"),
        sa.CheckConstraint("longest >= run_days", name="ck_user_streak_longest"),
    )
    for switch in _SWITCHES:
        op.add_column("site_settings", sa.Column(switch, sa.Boolean(), server_default="true", nullable=False))


def downgrade() -> None:
    for switch in reversed(_SWITCHES):
        op.drop_column("site_settings", switch)
    for table in ("user_streaks", "user_badges"):
        op.drop_table(table)
