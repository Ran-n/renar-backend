#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:51.884450
Revised: 2026/12/23 13:31:52.055173

Review, comment, report and notification schemas.
"""

from datetime import datetime

from pydantic import BaseModel, Field, model_validator

from ..constants import COMMENT_TEXT_MAX, REVIEW_TEXT_MAX
from ..models import MediaType
from .common import MAX_EPISODE_NUMBER, MAX_SEASON_NUMBER, PG_INT32_MAX, SafeStr, TrimmedStr

# ---------- reviews ----------


class ReviewCreate(BaseModel):
    text: TrimmedStr = Field(min_length=1, max_length=REVIEW_TEXT_MAX)
    rating: int = Field(ge=1, le=100)


class ReviewUpdate(BaseModel):
    text: TrimmedStr = Field(min_length=1, max_length=REVIEW_TEXT_MAX)
    rating: int = Field(ge=1, le=100)


class ReviewOut(BaseModel):
    """Public shape returned by every /media/reviews endpoint that produces a
    body — list, create (201), and update. Mirrors _review_out() in
    routers/reviews.py field-for-field so FastAPI's response_model= doesn't
    silently drop any field the frontend consumes."""

    id: int
    title_id: int
    user_id: int
    username: str
    avatar: str | None = None
    # premium flair fields (from users/premium.py's flair())
    badge: str | None = None
    ring_color: str | None = None
    name_color: str | None = None
    background: str | None = None
    is_reviewer: bool = False
    is_tester: bool = False
    text: str
    rating: int
    created_at: datetime
    updated_at: datetime
    mine: bool
    likes: int = 0
    dislikes: int = 0
    liked_by_me: bool = False
    disliked_by_me: bool = False
    reported_by_me: bool = False


# ---------- comments ----------


class CommentCreate(BaseModel):
    media_type: MediaType
    title_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)  # a catalog title, by its Renar id
    title: TrimmedStr | None = Field(default=None, min_length=1, max_length=300)  # a title the catalog doesn't know
    season: int | None = Field(default=None, ge=0, le=MAX_SEASON_NUMBER)
    episode: int | None = Field(default=None, ge=0, le=MAX_EPISODE_NUMBER)
    parent_id: int | None = Field(default=None, ge=1)  # reply target; must be in the same thread
    text: TrimmedStr = Field(min_length=1, max_length=COMMENT_TEXT_MAX)

    @model_validator(mode="after")
    def _scope_fits_the_type(self):
        # A thread is the whole title, or one episode of a show named by its
        # season AND episode: a film or book has no episodes, and a season
        # alone or an episode alone names no thread.
        if self.media_type != MediaType.tv_show and (self.season is not None or self.episode is not None):
            raise ValueError("a film or book thread has no season or episode")
        if (self.season is None) != (self.episode is None):
            raise ValueError("season and episode must be given together")
        return self


class ReportCreate(BaseModel):
    """Optional free-text reason sent with a report on a comment, a review
    or a profile (the three share one body shape)."""

    reason: SafeStr = Field(default="", max_length=500)


class CommentOut(BaseModel):
    """Public shape returned by GET /comments and POST /comments. Mirrors
    _comment_out() in routers/comments.py field-for-field — see that
    function for the per-field semantics. Replies are nested recursively;
    model_rebuild() below resolves the forward reference. A placeholder, left
    by a deleted account while others' replies hang from it, has no user_id,
    no username and an empty text."""

    id: int
    user_id: int | None
    parent_id: int | None = None
    username: str | None
    avatar: str | None = None
    # premium flair fields (from users/premium.py's flair())
    badge: str | None = None
    ring_color: str | None = None
    name_color: str | None = None
    background: str | None = None
    is_reviewer: bool = False
    is_tester: bool = False
    text: str
    created_at: datetime
    likes: int
    dislikes: int
    liked_by_me: bool
    disliked_by_me: bool
    mine: bool
    reported_by_me: bool
    seen_by_author: bool
    author_rating: int | None = None
    replies: list["CommentOut"] = []  # noqa: UP037 — self-reference; removing quotes causes NameError at class body eval


CommentOut.model_rebuild()


# ---------- notifications ----------


class NotificationOut(BaseModel):
    """Public shape returned by GET /notifications. Mirrors _out() in
    routers/notifications.py field-for-field."""

    id: int
    kind: str
    title: str
    body: str
    media_item_id: int | None = None
    season: int | None = None
    episode: int | None = None
    read: bool
    created_at: datetime


class UnreadCountOut(BaseModel):
    """Shape returned by GET /notifications/unread_count."""

    count: int
