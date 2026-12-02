#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.244348
Revised: 2026/12/01 10:28:37.933512

status changes

Every status a library entry has had, with the moment it got it (item 58):
``status_changes``, written by a trigger on ``media_items``. Each entry that
exists when this runs gets one row with its current status and no date,
meaning "since before this was recorded".

The trigger SQL is a frozen copy as it stood when this revision was written:
migrations never import the app (tests/test_migrations.py).

Downgrade drops the trigger, the function and the table: the history is lost.

Revision ID: 5a1c9e7d3b20
Revises: c9630a089934
Create Date: 2026-12-01 10:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "5a1c9e7d3b20"
down_revision: str | Sequence[str] | None = "c9630a089934"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_TRIGGER_SQL = """
CREATE OR REPLACE FUNCTION trg_media_items_status_history() RETURNS trigger AS $$
BEGIN
    INSERT INTO status_changes (media_item_id, status, changed_at)
    VALUES (NEW.id, NEW.status, clock_timestamp());
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_status_history_insert ON media_items;
CREATE TRIGGER media_items_status_history_insert
AFTER INSERT ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_status_history();

DROP TRIGGER IF EXISTS media_items_status_history_update ON media_items;
CREATE TRIGGER media_items_status_history_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (OLD.status IS DISTINCT FROM NEW.status)
EXECUTE FUNCTION trg_media_items_status_history();
"""


def upgrade() -> None:
    op.create_table(
        "status_changes",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column(
            "media_item_id",
            sa.Integer(),
            sa.ForeignKey("media_items.id", ondelete="CASCADE"),
            nullable=False,
        ),
        sa.Column(
            "status",
            postgresql.ENUM(
                "want_to_watch", "watching", "paused", "completed", "dropped", name="watchstatus", create_type=False
            ),
            nullable=False,
        ),
        sa.Column("changed_at", sa.DateTime(timezone=True), nullable=True),
    )
    op.create_index(
        "ix_status_changes_media_item_id_changed_at",
        "status_changes",
        ["media_item_id", "changed_at"],
    )
    op.execute(
        "INSERT INTO status_changes (media_item_id, status, changed_at) SELECT id, status, NULL FROM media_items"
    )
    op.execute(_TRIGGER_SQL)


def downgrade() -> None:
    op.execute("DROP TRIGGER IF EXISTS media_items_status_history_update ON media_items")
    op.execute("DROP TRIGGER IF EXISTS media_items_status_history_insert ON media_items")
    op.execute("DROP FUNCTION IF EXISTS trg_media_items_status_history()")
    op.drop_index("ix_status_changes_media_item_id_changed_at", table_name="status_changes")
    op.drop_table("status_changes")
