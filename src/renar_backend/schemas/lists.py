#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:52.254130
Revised: 2026/12/26 18:39:45.566913

User list and social feed schemas.
"""

from datetime import datetime

from pydantic import BaseModel, Field

from ..models import MediaType
from .common import PG_INT32_MAX, TrimmedStr

# The most titles one list holds: adding past it answers 409 with this number, and a
# reorder names at most this many items.
MAX_ITEMS_PER_LIST = 2000

# ---------- lists ----------


class ListCreate(BaseModel):
    name: TrimmedStr = Field(min_length=1, max_length=100)


class ListUpdate(BaseModel):
    name: TrimmedStr = Field(min_length=1, max_length=100)


class ListItemCreate(BaseModel):
    # same target-resolution shape as CommentCreate: a catalog title by its
    # Renar title_id, or a title the catalog doesn't know by its name
    media_type: MediaType
    title_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    title: TrimmedStr | None = Field(default=None, min_length=1, max_length=300)


class ListItemReorder(BaseModel):
    # every item id currently in the list, in the caller's desired order —
    # position is rewritten wholesale from this, not diffed against the
    # existing order (see routers/lists.py)
    item_ids: list[int] = Field(min_length=1, max_length=MAX_ITEMS_PER_LIST)


class ListItemOut(BaseModel):
    """One title inside a custom list — shape returned by POST /{list_id}/items
    and embedded in the items array of ListDetailOut."""

    id: int
    title_id: int
    media_type: MediaType
    title: str
    poster_url: str | None = None
    position: int


class ListOut(BaseModel):
    """Summary of a custom list (no items) — shape returned by GET /lists,
    POST /lists, and PATCH /lists/{list_id}."""

    id: int
    name: str
    item_count: int
    created_at: datetime
    updated_at: datetime


class ListDetailOut(BaseModel):
    """Full custom list including its ordered items — shape returned by
    GET /lists/{list_id} and PUT /lists/{list_id}/items/reorder."""

    id: int
    name: str
    item_count: int
    created_at: datetime
    updated_at: datetime
    items: list[ListItemOut] = []


# ---------- social ----------


class PublicUserOut(BaseModel):
    """Public profile shape returned by /users/search, /users/{user_id},
    /users/{user_id}/following, and /users/{user_id}/followers.
    Mirrors public_users_batch() in routers/social.py field-for-field."""

    id: int
    username: str
    avatar: str | None = None
    # premium flair (from users/premium.py's flair())
    badge: str | None = None
    ring_color: str | None = None
    name_color: str | None = None
    background: str | None = None
    is_reviewer: bool = False
    is_tester: bool = False
    created_at: datetime
    followers: int = 0
    following: int = 0
    items: int = 0
    total_watch_minutes: int = 0
    is_following: bool = False
    is_me: bool = False
    reported_by_me: bool = False


class FeedEntryOut(BaseModel):
    """One activity-feed item — shape returned by GET /feed.
    Mirrors the dict literal inside activity_feed() in routers/social.py."""

    user_id: int
    username: str
    # premium flair (from users/premium.py's flair())
    badge: str | None = None
    ring_color: str | None = None
    name_color: str | None = None
    background: str | None = None
    is_reviewer: bool = False
    is_tester: bool = False
    item_id: int
    title_id: int
    media_type: str
    title: str
    year: int | None = None
    poster_url: str | None = None
    status: str
    rating: int | None = None
    episodes_watched: int = 0  # a show's only
    total_episodes: int | None = None
    episodes_aired: int | None = None  # as in LibraryEntryOut
    episodes_left: int | None = None
    # a book's (item 74): pages read and the page total of the
    # reader's copy (their own count, else the book's)
    pages_read: int = 0
    page_count: int | None = None
    updated_at: datetime
