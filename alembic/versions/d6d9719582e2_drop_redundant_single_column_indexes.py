#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:38:31.551895
Revised: 2026/12/01 10:28:38.821078

drop redundant single column indexes

Nineteen single-column indexes repeat the leading column of a composite
unique key or index on the same table (uq_title_tmdb already serves
WHERE media_type = ..., uq_user_title serves WHERE user_id = ..., and so on).
Each one costs disk space and write time on every insert and update, and the
planner never needs it: the composite answers the same lookups.

The foreign keys stay indexed through those composites, so the constraint
checks on delete keep their index.

Downgrade recreates the same nineteen indexes.

Revision ID: d6d9719582e2
Revises: 46cd91af5c18
Create Date: 2026-11-29 00:00:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "d6d9719582e2"
down_revision: str | Sequence[str] | None = "46cd91af5c18"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_LOCKS = (
    "LOCK TABLE "
    "comment_likes, comment_reports, episode_custom_stills, episode_rating_aggregates, "
    "episode_watches, episodes, follows, list_items, "
    "media_items, notifications, request_days, review_likes, "
    "review_reports, reviews, season_ratings, titles, "
    "tmdb_cache, user_blocks, user_reports "
    "IN ACCESS EXCLUSIVE MODE;"
)

_LOCK_TIMEOUT = "300ms"
_LOCK_ATTEMPTS = 100


def _lock(statement: str) -> None:
    """Take every lock the migration needs or none, retrying while a request
    holds one (a plpgsql exception block is a savepoint: leaving it by an
    error releases the locks it took). Gives up with nothing changed."""
    op.execute(f"SET LOCAL lock_timeout = '{_LOCK_TIMEOUT}'")
    op.execute(f"""
        DO $$
        BEGIN
            FOR attempt IN 1..{_LOCK_ATTEMPTS} LOOP
                BEGIN
                    {statement}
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
    _lock(_LOCKS)
    op.execute("DROP INDEX ix_titles_media_type")
    op.execute("DROP INDEX ix_episode_rating_aggregates_title_id")
    op.execute("DROP INDEX ix_episodes_title_id")
    op.execute("DROP INDEX ix_tmdb_cache_title_id")
    op.execute("DROP INDEX ix_follows_follower_id")
    op.execute("DROP INDEX ix_media_items_user_id")
    op.execute("DROP INDEX ix_request_days_user_id")
    op.execute("DROP INDEX ix_reviews_user_id")
    op.execute("DROP INDEX ix_user_blocks_blocker_id")
    op.execute("DROP INDEX ix_user_reports_reported_user_id")
    op.execute("DROP INDEX ix_comment_likes_comment_id")
    op.execute("DROP INDEX ix_comment_reports_comment_id")
    op.execute("DROP INDEX ix_episode_custom_stills_media_item_id")
    op.execute("DROP INDEX ix_episode_watches_media_item_id")
    op.execute("DROP INDEX ix_list_items_list_id")
    op.execute("DROP INDEX ix_notifications_user_id")
    op.execute("DROP INDEX ix_review_likes_review_id")
    op.execute("DROP INDEX ix_review_reports_review_id")
    op.execute("DROP INDEX ix_season_ratings_media_item_id")


def downgrade() -> None:
    """Downgrade schema."""
    _lock(_LOCKS)
    op.execute("CREATE INDEX ix_titles_media_type ON titles (media_type)")
    op.execute("CREATE INDEX ix_episode_rating_aggregates_title_id ON episode_rating_aggregates (title_id)")
    op.execute("CREATE INDEX ix_episodes_title_id ON episodes (title_id)")
    op.execute("CREATE INDEX ix_tmdb_cache_title_id ON tmdb_cache (title_id)")
    op.execute("CREATE INDEX ix_follows_follower_id ON follows (follower_id)")
    op.execute("CREATE INDEX ix_media_items_user_id ON media_items (user_id)")
    op.execute("CREATE INDEX ix_request_days_user_id ON request_days (user_id)")
    op.execute("CREATE INDEX ix_reviews_user_id ON reviews (user_id)")
    op.execute("CREATE INDEX ix_user_blocks_blocker_id ON user_blocks (blocker_id)")
    op.execute("CREATE INDEX ix_user_reports_reported_user_id ON user_reports (reported_user_id)")
    op.execute("CREATE INDEX ix_comment_likes_comment_id ON comment_likes (comment_id)")
    op.execute("CREATE INDEX ix_comment_reports_comment_id ON comment_reports (comment_id)")
    op.execute("CREATE INDEX ix_episode_custom_stills_media_item_id ON episode_custom_stills (media_item_id)")
    op.execute("CREATE INDEX ix_episode_watches_media_item_id ON episode_watches (media_item_id)")
    op.execute("CREATE INDEX ix_list_items_list_id ON list_items (list_id)")
    op.execute("CREATE INDEX ix_notifications_user_id ON notifications (user_id)")
    op.execute("CREATE INDEX ix_review_likes_review_id ON review_likes (review_id)")
    op.execute("CREATE INDEX ix_review_reports_review_id ON review_reports (review_id)")
    op.execute("CREATE INDEX ix_season_ratings_media_item_id ON season_ratings (media_item_id)")
