#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:06:43.904053
Revised: 2026/12/08 18:06:43.904053

The ranking leaves banned accounts out: app_counters.total_users counts
confirmed accounts that aren't banned, and the update trigger also fires on a
ban or an unban (trg_users_counted replaces trg_users_email_confirmed). The
counter is recounted once here. Downgrade puts back the confirmed-only rule
and its count.
"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "2b8d5f0c7e13"
down_revision: str | Sequence[str] | None = "95aea857ab64"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies, never imported from renar_backend.db_triggers (which holds
# today's SQL and may name columns a later migration adds).
_COUNTED_SQL = """
CREATE OR REPLACE FUNCTION trg_users_count() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.email_confirmed AND NOT NEW.banned THEN
            UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        IF OLD.email_confirmed AND NOT OLD.banned THEN
            UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
        END IF;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION trg_users_counted() RETURNS trigger AS $$
DECLARE
    was BOOLEAN := OLD.email_confirmed AND NOT OLD.banned;
    now_counted BOOLEAN := NEW.email_confirmed AND NOT NEW.banned;
BEGIN
    IF now_counted AND NOT was THEN
        UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
    ELSIF was AND NOT now_counted THEN
        UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS users_email_confirmed_update ON users;
DROP FUNCTION IF EXISTS trg_users_email_confirmed();
DROP TRIGGER IF EXISTS users_counted_update ON users;
CREATE TRIGGER users_counted_update
AFTER UPDATE ON users
FOR EACH ROW
WHEN (OLD.email_confirmed IS DISTINCT FROM NEW.email_confirmed OR OLD.banned IS DISTINCT FROM NEW.banned)
EXECUTE FUNCTION trg_users_counted();

UPDATE app_counters SET total_users = (SELECT COUNT(*) FROM users WHERE email_confirmed AND NOT banned) WHERE id = 1;
"""

_CONFIRMED_ONLY_SQL = """
CREATE OR REPLACE FUNCTION trg_users_count() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.email_confirmed THEN
            UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        IF OLD.email_confirmed THEN
            UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
        END IF;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION trg_users_email_confirmed() RETURNS trigger AS $$
BEGIN
    IF NEW.email_confirmed AND NOT OLD.email_confirmed THEN
        UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
    ELSIF OLD.email_confirmed AND NOT NEW.email_confirmed THEN
        UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS users_counted_update ON users;
DROP FUNCTION IF EXISTS trg_users_counted();
DROP TRIGGER IF EXISTS users_email_confirmed_update ON users;
CREATE TRIGGER users_email_confirmed_update
AFTER UPDATE ON users
FOR EACH ROW
WHEN (OLD.email_confirmed IS DISTINCT FROM NEW.email_confirmed)
EXECUTE FUNCTION trg_users_email_confirmed();

UPDATE app_counters SET total_users = (SELECT COUNT(*) FROM users WHERE email_confirmed) WHERE id = 1;
"""


def upgrade() -> None:
    op.execute(_COUNTED_SQL)


def downgrade() -> None:
    op.execute(_CONFIRMED_ONLY_SQL)
