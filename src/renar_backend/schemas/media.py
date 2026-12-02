#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:52.883043
Revised: 2026/12/01 09:11:02.099985

Media, library entry, episode and rating schemas.
"""

from datetime import date, datetime
from typing import Annotated

from pydantic import AwareDatetime, BaseModel, ConfigDict, Field, field_validator, model_validator

from ..models import MediaType, WatchPlace, WatchStatus
from .common import (
    _POSTER_HOSTS,
    MAX_EPISODE_NUMBER,
    MAX_EPISODES_WATCHED,
    MAX_RUNTIME_MINUTES,
    MAX_SEASON_NUMBER,
    MAX_TOTAL_EPISODES,
    PG_INT32_MAX,
    SafeStr,
)

# ---------- media ----------


class TitleOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    media_type: MediaType
    tmdb_id: int | None = None
    title: str
    year: int | None = None
    poster_url: str | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    total_seasons: int | None = None
    genres: list[str] = []
    overview: str | None = None
    tagline: str | None = None
    show_status: str | None = None
    release_date: date | None = None


class LibraryEntryCreate(BaseModel):
    # title-identifying fields: used once, to find-or-create the shared Title
    media_type: MediaType
    title: SafeStr = Field(min_length=1, max_length=300)
    year: int | None = Field(default=None, ge=1880, le=2100)
    poster_url: str | None = Field(default=None, max_length=500)
    tmdb_id: int | None = Field(default=None, le=PG_INT32_MAX)
    runtime_minutes: int | None = Field(default=None, ge=0, le=MAX_RUNTIME_MINUTES)
    total_episodes: int | None = Field(default=None, ge=0, le=MAX_TOTAL_EPISODES)
    genres: list[str] | None = Field(default=None, max_length=20)
    # user-owned fields
    url: SafeStr | None = Field(default=None, max_length=500)
    status: WatchStatus = WatchStatus.want_to_watch
    rating: int | None = Field(default=None, ge=1, le=100)
    notes: SafeStr | None = None
    current_season: int | None = Field(default=None, ge=0, le=MAX_SEASON_NUMBER)
    current_episode: int | None = Field(default=None, ge=0, le=MAX_EPISODE_NUMBER)
    episodes_watched: int = Field(default=0, ge=0, le=MAX_EPISODES_WATCHED)
    is_favorite: bool = False

    @field_validator("poster_url")
    @classmethod
    def _known_poster_host(cls, value: str | None) -> str | None:
        # dropped, not refused: the poster is optional and TMDB fills it in
        return value if value is not None and value.startswith(_POSTER_HOSTS) else None


class LibraryEntryUpdate(BaseModel):
    # relink an unmatched entry (Title.tmdb_id is None) to a TMDB match the
    # user picked in the "Link to catalog" search — see update_media's
    # _relink_tmdb. Not usable to change an already-linked entry's match.
    tmdb_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    url: SafeStr | None = Field(default=None, max_length=500)
    status: WatchStatus | None = None
    rating: int | None = Field(default=None, ge=1, le=100)
    notes: SafeStr | None = None
    current_season: int | None = Field(default=None, ge=0, le=MAX_SEASON_NUMBER)
    current_episode: int | None = Field(default=None, ge=0, le=MAX_EPISODE_NUMBER)
    episodes_watched: int | None = Field(default=None, ge=0, le=MAX_EPISODES_WATCHED)
    is_favorite: bool | None = None

    @field_validator("status", "episodes_watched", "is_favorite")
    @classmethod
    def _not_explicitly_null(cls, v: object, info) -> object:
        # These three fields are Optional only so a PATCH can omit them
        # (leave unchanged, via update_media's exclude_unset=True) — none of
        # them is nullable on the DB side (media_items.status/episodes_watched/
        # is_favorite are all NOT NULL). Explicitly sending e.g.
        # {"status": null} or {"is_favorite": null} used to reach
        # setattr(item, field, None) and die as an unhandled IntegrityError
        # (500); fuzz-discovered on both status and is_favorite.
        if v is None:
            raise ValueError(f"{info.field_name} must not be explicitly null")
        return v


class LibraryEntryOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: int
    media_type: MediaType
    title: str
    display_title: str
    original_title: str | None = None
    year: int | None = None
    poster_url: str | None = None  # custom override when set + owner premium
    custom_poster_url: str | None = None  # the stored override itself (picker UI)
    custom_poster_source_url: str | None = None  # TMDB URL it was picked from, if known (picker UI)
    backdrop_url: str | None = None  # custom override when set + owner premium
    custom_backdrop_url: str | None = None  # the stored override itself (picker UI)
    custom_backdrop_source_url: str | None = None  # TMDB URL it was picked from, if known (picker UI)
    tmdb_id: int | None = None
    runtime_minutes: int | None = None
    total_episodes: int | None = None
    total_seasons: int | None = None
    genres: list[str] = []
    overview: str | None = None
    tagline: str | None = None
    show_status: str | None = None
    release_date: date | None = None
    url: str | None = None
    status: WatchStatus
    rating: int | None = None
    notes: str | None = None
    current_season: int | None = None
    current_episode: int | None = None
    current_episode_name: str | None = None
    current_season_total_episodes: int | None = None
    next_season: int | None = None
    next_episode: int | None = None
    next_episode_name: str | None = None
    next_season_total_episodes: int | None = None
    episodes_watched: int
    is_favorite: bool
    created_at: datetime
    updated_at: datetime
    last_watched_at: datetime | None = None  # owner only (OWNER_ONLY_ENTRY_FIELDS)


# Fields of a library entry that only its owner may read: the private notes
# and the personal link. Other users see the rest (title, status, rating,
# progress). GDPR art. 25 — private by default.
OWNER_ONLY_ENTRY_FIELDS = ("notes", "url", "last_watched_at")


def redact_for(viewer_id: int, entry) -> LibraryEntryOut:
    """Return ``entry`` as a LibraryEntryOut, with the owner-only fields
    blanked unless ``viewer_id`` is the entry's owner."""
    out = LibraryEntryOut.model_validate(entry)
    if entry.user_id == viewer_id:
        return out
    return out.model_copy(update=dict.fromkeys(OWNER_ONLY_ENTRY_FIELDS))


class MediaKeyOut(BaseModel):
    """One row of GET /media/keys — the minimal identity of a library entry,
    just enough for Explore's "already in my library" membership check.
    Mirrors the dict literal in routers/media.py's list_media_keys()."""

    media_type: MediaType
    tmdb_id: int | None = None
    title: str
    url: str | None = None


class TitleRatingOut(BaseModel):
    """Renar community average+count for one title or one episode — shape
    returned by GET /media/ratings and GET /media/episode-ratings, and the
    per-tmdb_id value inside POST /media/ratings/batch's response map.
    ``average`` is None exactly when ``count`` is 0 (no ratings yet)."""

    average: int | None = None
    count: int


class EpisodeRatingOut(BaseModel):
    """Renar community average+count for one episode of a show — one
    element of GET /media/episode-ratings/show. Only rated episodes are
    listed, so `count` is at least 1 and `average` is always set."""

    season: int
    episode: int
    average: int
    count: int


# ---------- episodes ----------


class WatchDateSet(BaseModel):
    """Optional date of a watch the request makes (item 60). Without `watched_at`
    the watch is dated now. `utc_offset_minutes` is the clock it was seen on;
    without it the X-UTC-Offset header applies."""

    watched_at: AwareDatetime | None = None
    utc_offset_minutes: int | None = Field(default=None, ge=-840, le=840)


class WatchDateEdit(BaseModel):
    """PATCH /media/{id}/watch-date: the date of a first watch. Without `season` and
    `episode` it is a film's newest watch."""

    season: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)
    episode: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)
    watched_at: AwareDatetime
    utc_offset_minutes: int | None = Field(default=None, ge=-840, le=840)


class WatchPlaceSet(BaseModel):
    """Where a watch happened (item 66). `provider_id` names the streaming service
    and is required exactly when `place` is "streaming"; `place: null` clears both."""

    place: WatchPlace | None = None
    provider_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)

    @model_validator(mode="after")
    def _service_goes_with_streaming(self):
        if self.place == WatchPlace.streaming and self.provider_id is None:
            raise ValueError("a streaming place needs a provider_id")
        if self.place != WatchPlace.streaming and self.provider_id is not None:
            raise ValueError("provider_id is only for the streaming place")
        return self


class WatchPlaceEdit(WatchPlaceSet):
    """PUT /media/{id}/watch-place: the place of an episode's first watch. Without `season`
    and `episode` it is a film's newest watch."""

    season: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)
    episode: int | None = Field(default=None, ge=0, le=PG_INT32_MAX)


class WatchEventDateEdit(BaseModel):
    """PATCH /media/{id}/rewatch-events/{event_id}/date: the date of one watch."""

    watched_at: AwareDatetime
    utc_offset_minutes: int | None = Field(default=None, ge=-840, le=840)


class EpisodeSet(WatchDateSet):
    watched: bool = True
    rating: int | None = Field(default=None, ge=1, le=100)


class EpisodeBulk(WatchDateSet):
    season: int = Field(ge=0, le=PG_INT32_MAX)
    episodes: list[Annotated[int, Field(ge=0, le=PG_INT32_MAX)]] = Field(min_length=1, max_length=500)
    watched: bool = True


class EpisodeStillOut(BaseModel):
    """Shape returned by both PUT and DELETE
    /media/{item_id}/episodes/{season}/{episode}/still — the two share one
    schema deliberately: the PUT returns the newly stored still, the DELETE
    returns the same two keys with both set to None, so a caller can update
    its own copy from either response without branching on the verb."""

    still_url: str | None = None
    still_source_url: str | None = None


class RatingsSummaryOut(BaseModel):
    """The per-item rating/progress rollup returned by every media.py endpoint
    that mutates watch state — PUT/POST on episodes, POST/DELETE rewatch,
    DELETE/PATCH on a rewatch event — and embedded (flattened, via `**`) in
    GET /media/{item_id}/episodes. Mirrors `_ratings_summary()` in
    routers/media.py field-for-field.

    The `item_*` fields are a deliberate echo of the LibraryEntry columns
    `_sync_progress()` may have just changed, so a caller can refresh its own
    copy of the entry without a follow-up GET (see that function's comment).
    """

    overall_rating: int | None = None
    episode_avg: int | None = None
    combined_score: int | None = None
    rated_episodes: int
    rewatch_count: int
    item_status: WatchStatus
    item_episodes_watched: int
    item_current_season: int | None = None
    item_current_episode: int | None = None
    # True only in the reply to an episode write (single or bulk) that just
    # took its season from not fully watched to fully watched: the cue to
    # offer rating the season. It says nothing about any rating value.
    season_completed: bool = False


class SeasonRatingSet(BaseModel):
    rating: int = Field(ge=1, le=100)


class SeasonRatingOut(BaseModel):
    """The caller's grade for one season: the reply to PUT
    /media/{item_id}/seasons/{season}/rating and one element of
    EpisodeListOut.season_ratings."""

    season: int
    rating: int


class EpisodeWatchOut(BaseModel):
    """One watched episode inside EpisodeListOut.watched. `watched_at` is the
    first watch's date and `utc_offset_minutes` its clock (null when unknown)."""

    season: int
    episode: int
    rating: int | None = None
    rewatch_count: int
    watched_at: datetime | None = None
    utc_offset_minutes: int | None = None
    place: WatchPlace | None = None  # where the first watch happened (item 66); null when not said
    provider_id: int | None = None  # the streaming service, with place "streaming" only


class EpisodeCustomStillOut(BaseModel):
    """One premium custom still inside EpisodeListOut.custom_stills. Distinct
    from EpisodeStillOut (the single-still PUT/DELETE response) because the
    listing has to say *which* episode each still belongs to, and a listed
    still always exists (its URL is never None)."""

    season: int
    episode: int
    still_url: str
    still_source_url: str | None = None


class EpisodeListOut(RatingsSummaryOut):
    """Shape returned by GET /media/{item_id}/episodes: the per-episode watch
    rows and custom stills, plus the flattened RatingsSummaryOut rollup the
    handler splices in with `**_ratings_summary(...)`."""

    watched: list[EpisodeWatchOut] = []
    # empty (not omitted) while the owner isn't premium — stills are kept but
    # not served once premium lapses, same rule as poster/backdrop overrides
    custom_stills: list[EpisodeCustomStillOut] = []
    # the caller's season grades, and the seasons they may rate right now
    # (every aired episode watched); a rated season can be missing from
    # completed_seasons when an episode was unwatched or a new one aired
    season_ratings: list[SeasonRatingOut] = []
    completed_seasons: list[int] = []
