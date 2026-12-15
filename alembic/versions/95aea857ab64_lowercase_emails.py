#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:02:03.561304
Revised: 2026/12/14 04:36:22.527997

Lower-case and trim every stored e-mail address, then let the database refuse
any other form. Sign-in and sign-up have compared normalized addresses
(credentials.normalize_email) only since 2026-07-21, so an older account with
capitals in its address could no longer be found by it. Two accounts whose
addresses differ only in case or spaces would become the same address: the
migration stops and names them, for the operator to settle first (change one
address with the admin panel), and changes nothing.
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "95aea857ab64"
down_revision: str | Sequence[str] | None = "9cd265b31149"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies of the rules in models.py (User.__table_args__).
_CHECKS = (
    ("ck_users_email_normalized", "email = lower(btrim(email))"),
    ("ck_users_pending_email_normalized", "pending_email IS NULL OR pending_email = lower(btrim(pending_email))"),
)


def _clashes(bind) -> list[str]:
    rows = bind.execute(
        sa.text(
            "SELECT string_agg(username, ', ' ORDER BY id) FROM users GROUP BY lower(btrim(email)) HAVING count(*) > 1"
        )
    )
    return [names for (names,) in rows]


def upgrade() -> None:
    bind = op.get_bind()
    clashes = _clashes(bind)
    if clashes:
        listed = "; ".join(clashes)
        raise RuntimeError(f"accounts whose e-mail addresses differ only in case or spaces: {listed}; aborting")
    op.execute("UPDATE users SET email = lower(btrim(email)) WHERE email <> lower(btrim(email))")
    op.execute(
        "UPDATE users SET pending_email = lower(btrim(pending_email)) "
        "WHERE pending_email IS NOT NULL AND pending_email <> lower(btrim(pending_email))"
    )
    for name, rule in _CHECKS:
        op.create_check_constraint(name, "users", rule)


def downgrade() -> None:
    # Reversible only in the schema. The lower-casing stays: it can't be undone (the
    # original capitals are gone). Dropping the CHECKs is what lets an older release
    # write an address again, so a rollback across this revision (self_update's
    # rollback_downgrade, deploy_prod's downgrade) must not raise.
    for name, _ in _CHECKS:
        op.drop_constraint(name, "users", type_="check")
