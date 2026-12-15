#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:49:56.117508
Revised: 2026/12/10 04:08:20.652622

user authenticators

Every account may have an authenticator now, not only an account with an
admin role: the app's sign-in asks for its code too. The secret, its version
and the replay guard move from ``admin_accounts`` to a table of their own,
``user_authenticators`` (one row per account, plus ``pending_secret_enc`` for
a set-up waiting for its first code), and ``admin_recovery_codes`` becomes
``authenticator_recovery_codes``, hanging off it. Every admin's row is copied
as it is (secret, version, last used step), so the same authenticator keeps
working and no panel session ends.

Downgrade puts the secrets of accounts with a role back on ``admin_accounts``
and drops every other account's authenticator and recovery codes (the old
schema has nowhere to keep them), and every set-up still waiting for its code.

Revision ID: a7c3e5f19d20
Revises: 4babb592e704
Create Date: 2026-12-10 09:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "a7c3e5f19d20"
down_revision: str | Sequence[str] | None = "4babb592e704"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_OLD, _NEW = "admin_recovery_codes", "authenticator_recovery_codes"
_UNIQUE = {_OLD: "uq_admin_recovery_code", _NEW: "uq_authenticator_recovery_code"}


def _rename_codes_table(old: str, new: str) -> None:
    op.rename_table(old, new)
    op.execute(f"ALTER TABLE {new} RENAME CONSTRAINT {old}_pkey TO {new}_pkey")
    op.execute(f"ALTER TABLE {new} RENAME CONSTRAINT {_UNIQUE[old]} TO {_UNIQUE[new]}")
    op.execute(f"ALTER SEQUENCE {old}_id_seq RENAME TO {new}_id_seq")


def upgrade() -> None:
    op.create_table(
        "user_authenticators",
        sa.Column("user_id", sa.Integer(), sa.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True),
        sa.Column("secret_enc", sa.LargeBinary(), nullable=True),
        sa.Column("pending_secret_enc", sa.LargeBinary(), nullable=True),
        sa.Column("version", sa.Integer(), server_default="0", nullable=False),
        sa.Column("last_step", sa.BigInteger(), nullable=True),
    )
    op.execute(
        "INSERT INTO user_authenticators (user_id, secret_enc, version, last_step) "
        "SELECT user_id, totp_secret_enc, totp_version, totp_last_step FROM admin_accounts"
    )
    op.drop_constraint(f"{_OLD}_user_id_fkey", _OLD, type_="foreignkey")
    _rename_codes_table(_OLD, _NEW)
    op.create_foreign_key(
        f"{_NEW}_user_id_fkey", _NEW, "user_authenticators", ["user_id"], ["user_id"], ondelete="CASCADE"
    )
    for name in ("totp_secret_enc", "totp_version", "totp_last_step"):
        op.drop_column("admin_accounts", name)


def downgrade() -> None:
    op.add_column("admin_accounts", sa.Column("totp_secret_enc", sa.LargeBinary(), nullable=True))
    op.add_column("admin_accounts", sa.Column("totp_version", sa.Integer(), server_default="0", nullable=False))
    op.add_column("admin_accounts", sa.Column("totp_last_step", sa.BigInteger(), nullable=True))
    op.execute(
        "UPDATE admin_accounts AS a SET totp_secret_enc = u.secret_enc, totp_version = u.version, "
        "totp_last_step = u.last_step FROM user_authenticators AS u WHERE u.user_id = a.user_id"
    )
    op.execute(f"DELETE FROM {_NEW} WHERE user_id NOT IN (SELECT user_id FROM admin_accounts)")
    op.drop_constraint(f"{_NEW}_user_id_fkey", _NEW, type_="foreignkey")
    _rename_codes_table(_NEW, _OLD)
    op.create_foreign_key(f"{_OLD}_user_id_fkey", _OLD, "admin_accounts", ["user_id"], ["user_id"], ondelete="CASCADE")
    op.drop_table("user_authenticators")
