#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:54.476420
Revised: 2026/12/20 17:56:50.523954

Rewatch, rating batch, import, export, upcoming and diary schemas.
"""

from datetime import datetime
from typing import Annotated, Literal

from pydantic import BaseModel, Field

from ..models import DateOrigin, MediaType, WatchScreen, WatchStatus
from .common import PG_INT32_MAX
from .media import RatingsSummaryOut, WatchDateSet

# ---------- rewatch ----------


class RewatchCreate(WatchDateSet):
    season: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)
    episode: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)


class WatchEventRatingUpdate(BaseModel):
    """Payload for PATCH /media/{item_id}/rewatch-events/{event_id}.

    Sets or clears the rating for one specific watch-through. When the
    targeted event is the latest for its (season, episode) scope, the
    cache column (LibraryEntry.rating / EpisodeWatch.rating) is updated
    too so the community aggregate stays in sync.
    """

    rating: int | None = Field(default=None, ge=1, le=100)


class UndoRewatchOut(RatingsSummaryOut):
    """Shape returned by DELETE /media/{item_id}/rewatch — the standard
    RatingsSummaryOut plus one extra flag. `rating_cleared` reports whether
    undoing the watch-through actually changed the denormalized cache rating
    (LibraryEntry.rating / EpisodeWatch.rating), so the frontend can tell the
    user their rating went away instead of silently dropping it."""

    rating_cleared: bool


class WatchEventOut(BaseModel):
    """One watch-through in GET /media/{item_id}/rewatch-events, newest first.
    `is_initial` marks the first watch rather than a rewatch; it is coerced
    from a nullable column (NULL on pre-`is_initial` rows counts as a
    rewatch), so it is always a real bool here, never None."""

    id: int
    watched_at: datetime
    rating: int | None = None
    is_initial: bool
    utc_offset_minutes: int | None = None  # the caller's clock for this watch; null when unknown
    date_origin: DateOrigin | None = None  # how the date came about; null when unknown (item 61)
    screen: WatchScreen | None = None  # what it was watched on; null when not said (item 66)
    provider_id: int | None = None  # the platform it came from (GET /streaming/providers)


class StatusChangeOut(BaseModel):
    """One status a title has had, in GET /media/{item_id}/status-history,
    newest first. `changed_at` is null when the moment isn't known (an entry
    from before this was recorded, or a status an import set)."""

    status: WatchStatus
    changed_at: datetime | None = None


# ---------- ratings ----------


class RatingsBatchRequest(BaseModel):
    """POST /media/ratings/batch: up to 100 titles by their Renar title ids (item 85)."""

    title_ids: list[Annotated[int, Field(ge=1, le=PG_INT32_MAX)]] = Field(min_length=1, max_length=100)


# ---------- import ----------


class ImportSourceOut(BaseModel):
    """One importable origin — shape returned by GET /import/sources."""

    kind: str
    label: str


class ImportStartedOut(BaseModel):
    """Shape returned by POST /import (202 Accepted)."""

    status: str
    kind: str


class ImportStatusOut(BaseModel):
    """Live-or-persisted import progress — shape returned by GET /import/status.

    ``summary`` is a free-form dict whose keys depend on the importer kind
    (renar vs. tvtime); ``None`` while an import has never run or is still
    in-flight.
    """

    stage: str
    finished: bool
    error: str | None = None
    summary: dict | None = None
    done: int
    total: int
    kind: str | None = None


# ---------- export ----------


class ExportRequestedOut(BaseModel):
    """Shape returned by POST /export/data (202 Accepted)."""

    status: str


class ExportStatusOut(BaseModel):
    """Shape returned by GET /export/data/status.

    ``error`` is only present when ``state`` is ``"failed"``; omitting it
    for every other state avoids a spurious ``null`` in the JSON body.
    """

    state: str
    error: str | None = None


# ---------- upcoming ----------


class UpcomingItemOut(BaseModel):
    """One upcoming release (TV episode or film) — shape returned by
    GET /upcoming and GET /upcoming/history."""

    item_id: int
    title_id: int
    media_type: str
    title: str
    poster_url: str | None = None
    date: str
    days_until: int
    season: int | None = None
    episode: int | None = None
    episode_name: str | None = None


# ---------- diary ----------


class DiaryEntryOut(BaseModel):
    """One watch in GET /diary: a watched episode (`type` "episode", with
    `season`/`episode` and the episode's name when the catalog has it) or a
    watched film or a finished book (`type` "film" or "book", those three null). `title` is the show's or
    film's display name, `item_id` the caller's library entry for it, and
    `rating` the caller's own 1-100 grade for that episode or film."""

    type: Literal["film", "episode", "book"]
    item_id: int
    title_id: int
    media_type: MediaType
    title: str
    poster_url: str | None = None
    watched_at: datetime
    utc_offset_minutes: int | None = None  # the watch's own clock; null when unknown
    date_origin: DateOrigin | None = None  # how the date came about; null when unknown (item 61)
    screen: WatchScreen | None = None  # what it was watched on; null when not said (item 66)
    provider_id: int | None = None  # the platform it came from (GET /streaming/providers)
    rating: int | None = None
    season: int | None = None
    episode: int | None = None
    episode_name: str | None = None
