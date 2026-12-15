#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:26:32.195423
Revised: 2026/12/10 05:26:32.195423

re-add book media type

Books come back (item 72): ``book`` joins the ``mediatype`` enum, a book's
identity is its Open Library work id (``titles.openlibrary_work_id``, unique
per media type), its length is ``titles.page_count``, its authors live in
``authors`` and ``title_authors``, and each library entry keeps its own
``pages_read`` and, optionally, the pages of the reader's copy
(``edition_pages``).

The enum value is added first, in its own autocommit block, since PostgreSQL
won't use a value added in the same transaction. Downgrade deletes every
book with all its rows (library entries and their watches, comments,
reviews, list items) and then rebuilds the enum without ``book``, the way
a3f8c1e97b52 removed it.

Revision ID: 7a1b1bf45f01
Revises: a7c3e5f19d20
Create Date: 2026-12-10 12:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "7a1b1bf45f01"
down_revision: str | Sequence[str] | None = "a7c3e5f19d20"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_BOOKS = "SELECT id FROM titles WHERE media_type = 'book'"
_BOOK_ENTRIES = f"SELECT id FROM media_items WHERE title_id IN ({_BOOKS})"
_BOOK_COMMENTS = f"SELECT id FROM comments WHERE title_id IN ({_BOOKS})"
_BOOK_REVIEWS = f"SELECT id FROM reviews WHERE title_id IN ({_BOOKS})"
_ENTRY_CHILDREN = (
    "watch_events",
    "episode_watches",
    "season_ratings",
    "episode_custom_stills",
    "notifications",
    "status_changes",
)
_TITLE_CHILDREN = (
    "list_items",
    "tmdb_cache",
    "title_genres",
    "title_companies",
    "title_networks",
    "title_countries",
    "title_people",
    "episodes",
    "episode_rating_aggregates",
)


def upgrade() -> None:
    with op.get_context().autocommit_block():
        op.execute("ALTER TYPE mediatype ADD VALUE IF NOT EXISTS 'book'")
    op.add_column("titles", sa.Column("openlibrary_work_id", sa.String(length=20), nullable=True))
    op.add_column("titles", sa.Column("page_count", sa.Integer(), nullable=True))
    op.create_check_constraint("ck_title_page_count_positive", "titles", "page_count > 0")
    op.create_index(
        "uq_title_openlibrary",
        "titles",
        ["media_type", "openlibrary_work_id"],
        unique=True,
        postgresql_where=sa.text("openlibrary_work_id IS NOT NULL"),
    )
    op.add_column("media_items", sa.Column("pages_read", sa.Integer(), server_default="0", nullable=False))
    op.add_column("media_items", sa.Column("edition_pages", sa.Integer(), nullable=True))
    op.create_check_constraint("ck_media_item_pages_read", "media_items", "pages_read >= 0")
    op.create_check_constraint("ck_media_item_edition_pages", "media_items", "edition_pages > 0")
    op.create_table(
        "authors",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("openlibrary_author_id", sa.String(length=20), nullable=True, unique=True),
        sa.Column("name", sa.String(length=300), nullable=False),
    )
    op.create_index(
        "uq_author_name_unlinked",
        "authors",
        ["name"],
        unique=True,
        postgresql_where=sa.text("openlibrary_author_id IS NULL"),
    )
    op.create_table(
        "title_authors",
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True),
        sa.Column("author_id", sa.Integer(), sa.ForeignKey("authors.id"), primary_key=True),
        sa.Column("position", sa.SmallInteger(), nullable=False),
    )
    op.create_index("ix_title_authors_author_id", "title_authors", ["author_id"])


def _delete_books() -> None:
    """Every book and every row hanging off it, children first."""
    for table in _ENTRY_CHILDREN:
        op.execute(f"DELETE FROM {table} WHERE media_item_id IN ({_BOOK_ENTRIES})")
    op.execute(f"DELETE FROM media_items WHERE title_id IN ({_BOOKS})")
    for table in ("comment_likes", "comment_reports"):
        op.execute(f"DELETE FROM {table} WHERE comment_id IN ({_BOOK_COMMENTS})")
    op.execute(f"DELETE FROM comments WHERE title_id IN ({_BOOKS})")
    for table in ("review_likes", "review_reports"):
        op.execute(f"DELETE FROM {table} WHERE review_id IN ({_BOOK_REVIEWS})")
    op.execute(f"DELETE FROM reviews WHERE title_id IN ({_BOOKS})")
    for table in _TITLE_CHILDREN:
        op.execute(f"DELETE FROM {table} WHERE title_id IN ({_BOOKS})")
    op.execute("DELETE FROM titles WHERE media_type = 'book'")


def downgrade() -> None:
    _delete_books()
    op.drop_index("ix_title_authors_author_id", table_name="title_authors")
    op.drop_table("title_authors")
    op.drop_index("uq_author_name_unlinked", table_name="authors")
    op.drop_table("authors")
    op.drop_constraint("ck_media_item_edition_pages", "media_items", type_="check")
    op.drop_constraint("ck_media_item_pages_read", "media_items", type_="check")
    op.drop_column("media_items", "edition_pages")
    op.drop_column("media_items", "pages_read")
    op.drop_index("uq_title_openlibrary", table_name="titles")
    op.drop_constraint("ck_title_page_count_positive", "titles", type_="check")
    op.drop_column("titles", "page_count")
    op.drop_column("titles", "openlibrary_work_id")
    op.execute("ALTER TYPE mediatype RENAME TO mediatype_old")
    op.execute("CREATE TYPE mediatype AS ENUM ('film', 'tv_show')")
    op.execute("ALTER TABLE titles ALTER COLUMN media_type TYPE mediatype USING media_type::text::mediatype")
    op.execute("DROP TYPE mediatype_old")
