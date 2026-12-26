#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:52.883043
Revised: 2026/12/26 18:39:45.629165

Media, library entry, episode and rating schemas.
"""

from datetime import date, datetime
from typing import Annotated

from pydantic import AliasChoices, AwareDatetime, BaseModel, ConfigDict, Field, field_validator, model_validator

from ..catalog.isbn import normalize_isbn
from ..constants import ENTRY_URL_MAX, LIBRARY_NOTES_MAX
from ..image_urls import edition_image_url
from ..models import EditionSource, MediaType, WatchScreen, WatchStatus
from ..openlibrary.ids import AUTHOR_ID, EDITION_ID, WORK_ID
from .common import (
    MAX_EPISODE_NUMBER,
    MAX_EPISODES_WATCHED,
    MAX_PAGE_COUNT,
    MAX_PAGES_READ,
    MAX_RUNTIME_MINUTES,
    MAX_SEASON_NUMBER,
    MAX_TOTAL_EPISODES,
    PG_INT32_MAX,
    POSTER_URL_MAX,
    SafeStr,
    TrimmedStr,
    is_shared_poster,
)

# ---------- media ----------

# Open Library's ids (item 72): a work ends in W. They are stored and matched
# inside the backend; no API field carries one (item 85).
OPENLIBRARY_WORK_ID = f"^{WORK_ID.pattern}$"
# The import side of the Renar export reads an author's and an edition's catalog ids (internal, never in the API).
OPENLIBRARY_AUTHOR_ID = f"^{AUTHOR_ID.pattern}$"
OPENLIBRARY_EDITION_ID = f"^{EDITION_ID.pattern}$"
MIN_SCREEN_YEAR = 1880  # the first films
MIN_BOOK_YEAR = -3000  # the oldest written works Open Library dates


class AuthorIn(BaseModel):
    """One author of a book being added, by name."""

    name: SafeStr = Field(min_length=1, max_length=300)


APP_LANGUAGE = r"^(en|gl|pt|es|eo)$"


def _isbn13(value: str | None) -> str | None:
    """An ISBN-10 or -13 (hyphens and spaces allowed) as its ISBN-13."""
    if value is None:
        return None
    isbn = normalize_isbn(value)
    if isbn is None:
        raise ValueError("not a valid ISBN (wrong length or check digit)")
    return isbn


class EditionOut(BaseModel):
    """One edition of a book (item 76): an entry's own, an item of GET
    /catalog/{id}/editions, or the edition an ISBN names. ``edition_id`` is
    Renar's own id (editions.id); ``language`` is the MARC code ("spa");
    ``poster_url`` this backend's cover URL, None when it has none."""

    model_config = ConfigDict(from_attributes=True)

    # read from the ORM row's ``id`` when built from an Edition
    edition_id: int = Field(validation_alias=AliasChoices("edition_id", "id"))
    isbn_13: str | None = None
    isbn_10: str | None = None
    page_count: int | None = None
    publisher: str | None = None
    publish_year: int | None = None
    language: str | None = None
    cover_id: int | None = Field(default=None, exclude=True)
    poster_url: str | None = None

    @model_validator(mode="after")
    def _cover(self):
        if self.poster_url is None and self.cover_id is not None:
            self.poster_url = edition_image_url(self.edition_id)
        return self


class AuthorOut(BaseModel):
    """One author of a book, in the order the catalog lists them. ``id`` is Renar's own."""

    model_config = ConfigDict(from_attributes=True)

    id: int
    name: str


class LibraryEntryCreate(BaseModel):
    # the title: a catalog title by its Renar id (title_id), or for a title the
    # catalog doesn't know, its name and type (find-or-create the shared Title)
    media_type: MediaType
    title_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    # trimmed first: a blank name would share one title row with every other blank one
    title: TrimmedStr | None = Field(default=None, min_length=1, max_length=300)
    # a book can be millennia old; a film or show starts in 1880 (_screen_year)
    year: int | None = Field(default=None, ge=MIN_BOOK_YEAR, le=2100)
    poster_url: str | None = Field(default=None, max_length=500)
    runtime_minutes: int | None = Field(default=None, ge=0, le=MAX_RUNTIME_MINUTES)
    total_episodes: int | None = Field(default=None, ge=0, le=MAX_TOTAL_EPISODES)
    genres: list[str] | None = Field(default=None, max_length=20)
    # a book's facts (item 72)
    page_count: int | None = Field(default=None, ge=1, le=MAX_PAGE_COUNT)
    authors: list[AuthorIn] | None = Field(default=None, max_length=20)
    # user-owned fields
    url: SafeStr | None = Field(default=None, max_length=ENTRY_URL_MAX)
    status: WatchStatus = WatchStatus.want_to_watch
    rating: int | None = Field(default=None, ge=1, le=100)
    notes: SafeStr | None = Field(default=None, max_length=LIBRARY_NOTES_MAX)
    current_season: int | None = Field(default=None, ge=0, le=MAX_SEASON_NUMBER)
    current_episode: int | None = Field(default=None, ge=0, le=MAX_EPISODE_NUMBER)
    episodes_watched: int = Field(default=0, ge=0, le=MAX_EPISODES_WATCHED)
    pages_read: int = Field(default=0, ge=0, le=MAX_PAGES_READ)
    edition_pages: int | None = Field(default=None, ge=1, le=MAX_PAGE_COUNT)
    # a book's edition (item 76): one picked by its Renar id, one an ISBN names, or (neither)
    # a guess by ``language``, the app language (the account's when not sent)
    edition_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    isbn: str | None = Field(default=None, max_length=20)
    language: str | None = Field(default=None, pattern=APP_LANGUAGE)
    is_favorite: bool = False

    _isbn = field_validator("isbn")(_isbn13)

    @field_validator("poster_url")
    @classmethod
    def _known_poster_host(cls, value: str | None) -> str | None:
        # an unknown host is dropped, not refused: the poster is optional and the catalog fills it in
        if value is None or not is_shared_poster(value):
            return None
        # a known host's URL past the image store's key length is refused: it could never be kept
        if len(value) > POSTER_URL_MAX:
            raise ValueError(f"a poster URL is at most {POSTER_URL_MAX} characters")
        return value

    @model_validator(mode="after")
    def _title_named(self):
        if self.title_id is None and self.title is None:
            raise ValueError("Provide title_id, or media_type and title")
        return self

    @model_validator(mode="after")
    def _screen_year(self):
        if self.media_type != MediaType.book and self.year is not None and self.year < MIN_SCREEN_YEAR:
            raise ValueError(f"a film or show's year starts at {MIN_SCREEN_YEAR}")
        if self.edition_id is not None and self.isbn is not None:
            raise ValueError("give an edition or an ISBN, not both")
        return self


class LibraryEntryUpdate(BaseModel):
    # relink an unmatched entry (its title has no catalog id) to the catalog
    # title the user picked in the "Link to catalog" search — see update_media's
    # _relink_catalog. Not usable to change an already-linked entry's match.
    title_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    url: SafeStr | None = Field(default=None, max_length=ENTRY_URL_MAX)
    status: WatchStatus | None = None
    rating: int | None = Field(default=None, ge=1, le=100)
    notes: SafeStr | None = Field(default=None, max_length=LIBRARY_NOTES_MAX)
    current_season: int | None = Field(default=None, ge=0, le=MAX_SEASON_NUMBER)
    current_episode: int | None = Field(default=None, ge=0, le=MAX_EPISODE_NUMBER)
    episodes_watched: int | None = Field(default=None, ge=0, le=MAX_EPISODES_WATCHED)
    pages_read: int | None = Field(default=None, ge=0, le=MAX_PAGES_READ)
    # null clears it: the title's page count applies again
    edition_pages: int | None = Field(default=None, ge=1, le=MAX_PAGE_COUNT)
    # the reader's edition (item 76): picked by its Renar id (null clears it), or named by an ISBN
    edition_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)
    isbn: str | None = Field(default=None, max_length=20)
    is_favorite: bool | None = None

    _isbn = field_validator("isbn")(_isbn13)

    @model_validator(mode="after")
    def _one_edition(self):
        if {"edition_id", "isbn"} <= self.model_fields_set:
            raise ValueError("give an edition or an ISBN, not both")
        if "isbn" in self.model_fields_set and self.isbn is None:
            raise ValueError("isbn must not be explicitly null")
        return self

    @field_validator("title_id", "status", "episodes_watched", "pages_read", "is_favorite")
    @classmethod
    def _not_explicitly_null(cls, v: object, info) -> object:
        # These fields are Optional only so a PATCH can omit them (leave
        # unchanged, via update_media's exclude_unset=True) — none of them is
        # nullable on the DB side (media_items.status/episodes_watched/
        # pages_read/is_favorite are NOT NULL, and title_id names the entry's
        # title). Explicitly sending e.g. {"status": null} or {"is_favorite":
        # null} used to reach setattr(item, field, None) and die as an
        # unhandled IntegrityError (500); fuzz-discovered on both status and
        # is_favorite. A null title_id was silently ignored instead.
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
    custom_poster_artwork_id: str | None = None  # the catalog artwork it was picked from, if known (picker UI)
    backdrop_url: str | None = None  # custom override when set + owner premium
    custom_backdrop_url: str | None = None  # the stored override itself (picker UI)
    custom_backdrop_artwork_id: str | None = None  # the catalog artwork it was picked from, if known (picker UI)
    title_id: int | None = None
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
    # regular episodes only; null for a film, a book and a show whose episodes aren't known
    episodes_aired: int | None = None
    episodes_left: int | None = None  # aired and not watched; 0 once completed
    # a book's progress (item 72): pages_total is edition_pages, else page_count
    page_count: int | None = None
    authors: list[AuthorOut] = []
    pages_read: int = 0
    edition_pages: int | None = None
    pages_total: int | None = None
    progress_percent: int | None = None
    # the reader's edition and how it was chosen: "guess", "picked" or "isbn" (item 76)
    edition: EditionOut | None = None
    edition_source: EditionSource | None = None
    is_favorite: bool
    created_at: datetime
    updated_at: datetime
    last_watched_at: datetime | None = None  # owner only (OWNER_ONLY_ENTRY_FIELDS)

    @model_validator(mode="after")
    def _source_with_its_edition(self):
        # a guess that found no edition is stored as a source without one: not shown
        if self.edition is None:
            self.edition_source = None
        return self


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
    """One row of GET /media/keys — a library entry's identity and progress,
    just enough for Explore's "already in my library" marks and their bars.
    Mirrors the dict literal in routers/media.py's list_media_keys()."""

    media_type: MediaType
    title_id: int | None = None
    title: str
    url: str | None = None
    entry_id: int
    status: WatchStatus
    episodes_aired: int | None = None  # as in LibraryEntryOut
    episodes_left: int | None = None
    pages_read: int | None = None  # a book's only
    pages_total: int | None = None


class TitleRatingOut(BaseModel):
    """Renar community average+count for one title or one episode — shape
    returned by GET /media/ratings and GET /media/episode-ratings, and the
    per-title_id value inside POST /media/ratings/batch's response map.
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
    """Where a watch happened (item 66): what it was seen on (`screen`) and the platform it came from
    (`provider_id`, from `GET /streaming/providers`), each on its own. Null or left out clears it. Any other
    field is refused: an app that still sends `place` must not clear both by mistake."""

    model_config = ConfigDict(extra="forbid")

    screen: WatchScreen | None = None
    provider_id: int | None = Field(default=None, ge=1, le=PG_INT32_MAX)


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
    still_artwork_id: str | None = None  # the catalog still it was picked from, if known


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
    screen: WatchScreen | None = None  # what the first watch was seen on (item 66); null when not said
    provider_id: int | None = None  # the platform it came from (GET /streaming/providers)


class EpisodeCustomStillOut(BaseModel):
    """One premium custom still inside EpisodeListOut.custom_stills. Distinct
    from EpisodeStillOut (the single-still PUT/DELETE response) because the
    listing has to say *which* episode each still belongs to, and a listed
    still always exists (its URL is never None)."""

    season: int
    episode: int
    still_url: str
    still_artwork_id: str | None = None  # the catalog still it was picked from, if known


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
