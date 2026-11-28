#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:25:35.705219
Revised: 2026/11/25 10:50:20.864992

title_id changes move aggregates; value and self-follow checks

Repointing a library entry at another title (PATCH /media/{id} with
tmdb_id, or a merge of two duplicate titles) changed none of the stored
totals: the triggers on media_items ignored title_id. The old title kept the
entry's ratings, the user's watch minutes kept the old title's runtime, and
deleting the entry later subtracted from totals it was never added to. Both
triggers now react to title_id, and the totals are rebuilt from the rows
they summarise.

CHECK constraints now back the rules only the API enforced: reactions are
1 or -1, ratings are 1 to 100, nobody follows themselves. Rows that break
them are repaired first: a rating above 100 becomes 100, one below 1 is
"no rating" (NULL, or 1 for a review, whose rating is required), a reaction
keeps its sign, a zero reaction and a self-follow are deleted.

A confirmed account with a pending e-mail change used to be marked
unconfirmed, and the cleanup would delete it. Those are confirmed again. An
account that never confirmed is told apart by its sign-up code, still unused.

The server keeps running during an update. Every lock either direction needs
is taken first, at the strongest mode it needs later (ALTER TABLE and DROP
TRIGGER take ACCESS EXCLUSIVE; raising a weaker lock to it deadlocks with a
request that reads a table and then writes it). EXCLUSIVE on the others also
keeps out SELECT ... FOR UPDATE. The attempt gives up well within Postgres's
deadlock_timeout (1 s), releases what it got and tries again, so a request
holding one of the tables is never the one that is cancelled. Tables still
busy after a minute fail the migration, which then changed nothing.

Downgrade restores the previous triggers and drops the constraints. Repaired
rows and rebuilt totals stay: they were wrong before.

Revision ID: c4f1a8d2e6b3
Revises: f3a9c6e2b8d1
Create Date: 2026-11-25 00:00:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "c4f1a8d2e6b3"
down_revision: str | Sequence[str] | None = "f3a9c6e2b8d1"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies of the trigger SQL, new and previous: never import it from
# renar_backend.db_triggers (see tests/test_migrations.py).
_NEW_TRIGGERS = """
CREATE OR REPLACE FUNCTION trg_media_items_watch_minutes() RETURNS trigger AS $$
DECLARE
    old_title record;
    new_title record;
    old_contribution integer := 0;
    new_contribution integer := 0;
BEGIN
    -- each side uses its own title: a relink or a title merge moves the row
    -- to a title with a different runtime
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO old_title FROM titles WHERE id = OLD.title_id;
        old_contribution := _watch_minutes_contribution(
            OLD.status::text, OLD.episodes_watched, old_title.media_type::text,
            old_title.runtime_minutes, old_title.total_episodes
        );
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO new_title FROM titles WHERE id = NEW.title_id;
        new_contribution := _watch_minutes_contribution(
            NEW.status::text, NEW.episodes_watched, new_title.media_type::text,
            new_title.runtime_minutes, new_title.total_episodes
        );
    END IF;

    IF TG_OP = 'DELETE' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        RETURN NEW;
    ELSE
        IF OLD.user_id IS DISTINCT FROM NEW.user_id THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
            UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        ELSIF old_contribution IS DISTINCT FROM new_contribution THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes + (new_contribution - old_contribution)
            WHERE id = NEW.user_id;
        END IF;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_watch_minutes_update ON media_items;
CREATE TRIGGER media_items_watch_minutes_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (
    OLD.status IS DISTINCT FROM NEW.status
    OR OLD.episodes_watched IS DISTINCT FROM NEW.episodes_watched
    OR OLD.user_id IS DISTINCT FROM NEW.user_id
    OR OLD.title_id IS DISTINCT FROM NEW.title_id
)
EXECUTE FUNCTION trg_media_items_watch_minutes();

CREATE OR REPLACE FUNCTION trg_media_items_rating() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        RETURN NEW;
    ELSIF OLD.title_id IS DISTINCT FROM NEW.title_id THEN
        -- a relink or a title merge moved the entry: its overall rating and
        -- its episode ratings leave the old title and join the new one
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
        SELECT moved.title_id, ew.season, ew.episode, moved.sign * ew.rating, moved.sign
        FROM episode_watches ew
        CROSS JOIN (VALUES (OLD.title_id, -1), (NEW.title_id, 1)) AS moved(title_id, sign)
        WHERE ew.media_item_id = NEW.id AND ew.rating IS NOT NULL
        ON CONFLICT (title_id, season, episode) DO UPDATE
        SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
            rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
        RETURN NEW;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        UPDATE titles
        SET rating_sum = rating_sum + COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0),
            rating_count = rating_count
                + (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END)
        WHERE id = NEW.title_id;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_rating_update ON media_items;
CREATE TRIGGER media_items_rating_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (OLD.rating IS DISTINCT FROM NEW.rating OR OLD.title_id IS DISTINCT FROM NEW.title_id)
EXECUTE FUNCTION trg_media_items_rating();
"""

_OLD_TRIGGERS = """
CREATE OR REPLACE FUNCTION trg_media_items_watch_minutes() RETURNS trigger AS $$
DECLARE
    v_title_id integer;
    t_media_type text;
    t_runtime integer;
    t_total_episodes integer;
    old_contribution integer := 0;
    new_contribution integer := 0;
BEGIN
    IF TG_OP = 'DELETE' THEN
        v_title_id := OLD.title_id;
    ELSE
        v_title_id := NEW.title_id;
    END IF;

    SELECT media_type::text, runtime_minutes, total_episodes
    INTO t_media_type, t_runtime, t_total_episodes
    FROM titles WHERE id = v_title_id;

    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        old_contribution := _watch_minutes_contribution(
            OLD.status::text, OLD.episodes_watched, t_media_type, t_runtime, t_total_episodes
        );
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') THEN
        new_contribution := _watch_minutes_contribution(
            NEW.status::text, NEW.episodes_watched, t_media_type, t_runtime, t_total_episodes
        );
    END IF;

    IF TG_OP = 'DELETE' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        RETURN NEW;
    ELSE
        IF OLD.user_id IS DISTINCT FROM NEW.user_id THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
            UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        ELSIF old_contribution IS DISTINCT FROM new_contribution THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes + (new_contribution - old_contribution)
            WHERE id = NEW.user_id;
        END IF;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_watch_minutes_update ON media_items;
CREATE TRIGGER media_items_watch_minutes_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (
    OLD.status IS DISTINCT FROM NEW.status
    OR OLD.episodes_watched IS DISTINCT FROM NEW.episodes_watched
    OR OLD.user_id IS DISTINCT FROM NEW.user_id
)
EXECUTE FUNCTION trg_media_items_watch_minutes();

CREATE OR REPLACE FUNCTION trg_media_items_rating() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        RETURN NEW;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        UPDATE titles
        SET rating_sum = rating_sum + COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0),
            rating_count = rating_count
                + (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END)
        WHERE id = NEW.title_id;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_rating_update ON media_items;
CREATE TRIGGER media_items_rating_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (OLD.rating IS DISTINCT FROM NEW.rating)
EXECUTE FUNCTION trg_media_items_rating();
"""

_REPAIR_ROWS = (
    """
    UPDATE users SET email_confirmed = true
    WHERE pending_email IS NOT NULL AND NOT email_confirmed AND NOT EXISTS (
        SELECT 1 FROM email_confirmation_codes c
        WHERE c.user_id = users.id AND c.purpose = 'register' AND c.consumed_at IS NULL
    )
    """,
    "UPDATE comment_likes SET value = SIGN(value) WHERE value NOT IN (-1, 0, 1)",
    "DELETE FROM comment_likes WHERE value = 0",
    "DELETE FROM follows WHERE follower_id = followed_id",
    "UPDATE reviews SET rating = GREATEST(1, LEAST(100, rating)) WHERE rating NOT BETWEEN 1 AND 100",
    *(
        f"UPDATE {table} SET rating = CASE WHEN rating > 100 THEN 100 END WHERE rating NOT BETWEEN 1 AND 100"
        for table in ("media_items", "episode_watches", "watch_events")
    ),
)

_REBUILD_TOTALS = (
    """
    UPDATE users SET total_watch_minutes = fresh.total
    FROM (
        SELECT u.id, COALESCE(SUM(_watch_minutes_contribution(
            mi.status::text, mi.episodes_watched, t.media_type::text, t.runtime_minutes, t.total_episodes
        )), 0) AS total
        FROM users u
        LEFT JOIN media_items mi ON mi.user_id = u.id
        LEFT JOIN titles t ON t.id = mi.title_id
        GROUP BY u.id
    ) AS fresh
    WHERE users.id = fresh.id AND users.total_watch_minutes IS DISTINCT FROM fresh.total
    """,
    """
    UPDATE titles SET rating_sum = fresh.rating_sum, rating_count = fresh.rating_count
    FROM (
        SELECT t.id, COALESCE(SUM(mi.rating), 0) AS rating_sum, COUNT(mi.rating) AS rating_count
        FROM titles t
        LEFT JOIN media_items mi ON mi.title_id = t.id
        GROUP BY t.id
    ) AS fresh
    WHERE titles.id = fresh.id
      AND (titles.rating_sum, titles.rating_count) IS DISTINCT FROM (fresh.rating_sum, fresh.rating_count)
    """,
    "DELETE FROM episode_rating_aggregates",
    """
    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
    SELECT mi.title_id, ew.season, ew.episode, SUM(ew.rating), COUNT(ew.rating)
    FROM episode_watches ew
    JOIN media_items mi ON mi.id = ew.media_item_id
    WHERE ew.rating IS NOT NULL
    GROUP BY mi.title_id, ew.season, ew.episode
    """,
)

_CHECKS = (
    ("ck_comment_like_value", "comment_likes", "value IN (-1, 1)"),
    ("ck_follow_not_self", "follows", "follower_id <> followed_id"),
    ("ck_media_item_rating_range", "media_items", "rating BETWEEN 1 AND 100"),
    ("ck_episode_watch_rating_range", "episode_watches", "rating BETWEEN 1 AND 100"),
    ("ck_watch_event_rating_range", "watch_events", "rating BETWEEN 1 AND 100"),
    ("ck_review_rating_range", "reviews", "rating BETWEEN 1 AND 100"),
)

_ALTERED_TABLES = ", ".join(table for _, table, _ in _CHECKS)
_LOCK_ALTERED = f"LOCK TABLE {_ALTERED_TABLES} IN ACCESS EXCLUSIVE MODE;"
# app_counters and the aggregates are written by triggers on the others
_LOCK_UPDATED = "LOCK TABLE users, titles, app_counters, episode_rating_aggregates IN EXCLUSIVE MODE;"
_LOCK_TIMEOUT = "300ms"
_LOCK_ATTEMPTS = 100


def _lock(statements: str) -> None:
    """Take all the locks or none, until it works (a plpgsql exception block
    is a savepoint: leaving it by an error releases the locks it took)."""
    op.execute(f"SET LOCAL lock_timeout = '{_LOCK_TIMEOUT}'")
    op.execute(f"""
        DO $$
        BEGIN
            FOR attempt IN 1..{_LOCK_ATTEMPTS} LOOP
                BEGIN
                    {statements}
                    RETURN;
                EXCEPTION WHEN lock_not_available THEN
                    PERFORM pg_sleep(0.3);
                END;
            END LOOP;
            RAISE EXCEPTION 'the tables stayed busy, nothing was changed' USING ERRCODE = 'lock_not_available';
        END $$
    """)
    op.execute("SET LOCAL lock_timeout TO DEFAULT")


def upgrade() -> None:
    """Upgrade schema."""
    _lock(_LOCK_UPDATED + _LOCK_ALTERED)
    for sql in (*_REPAIR_ROWS, _NEW_TRIGGERS, *_REBUILD_TOTALS):
        op.execute(sql)
    for name, table, condition in _CHECKS:
        op.execute(f"ALTER TABLE {table} ADD CONSTRAINT {name} CHECK ({condition})")


def downgrade() -> None:
    """Downgrade schema."""
    _lock(_LOCK_ALTERED)
    for name, table, _ in _CHECKS:
        op.execute(f"ALTER TABLE {table} DROP CONSTRAINT {name}")
    op.execute(_OLD_TRIGGERS)
