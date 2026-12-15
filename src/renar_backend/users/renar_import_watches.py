#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.331554
Revised: 2026/12/15 08:46:02.201020

The watches of a library row in a Renar-export import: its episode watches,
its rewatches (watch events, capped per import) and its season grades, each
with the place it was watched and the streaming service it names (item 66).
A watch read from a file is checked as a request would be; what is unusable is
dropped (or kept, for a date) and counted in the import's tally.
"""

from collections import Counter
from datetime import UTC, datetime

from sqlalchemy.orm import Session

from ..constants import MAX_UTC_OFFSET_MINUTES
from ..models import DateOrigin, EpisodeWatch, SeasonRating, WatchEvent, WatchPlace
from ..tmdb.watch_providers import ProviderListUnavailable, store_provider
from .import_limits import episode_number, season_number, valid_rating
from .import_readers import json_objects, utc_stamp
from .renar_import_run import ImportRun


def rating_of(row: dict, dropped: Counter[str]) -> int | None:
    """The row's rating. It comes straight from a file, not a validated API
    request: a corrupted, hand-edited or foreign-version export could carry
    anything."""
    rating = valid_rating(row.get("rating"))
    if rating is None and row.get("rating") is not None:
        dropped["ratings outside 1-100"] += 1
    return rating


def _utc_offset(value: object) -> int | None:
    """A watch's offset from UTC from the file, or None when it is missing or
    outside -840..840 (the same range the server accepts, item 59)."""
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if -MAX_UTC_OFFSET_MINUTES <= value <= MAX_UTC_OFFSET_MINUTES else None


def _origin(value: object, dropped: Counter[str]) -> DateOrigin | None:
    """A watch's date origin from the file; None when unknown or not one of ours,
    and counted in `dropped` (a watch with no origin is kept without one)."""
    if value is None:
        return None
    try:
        return DateOrigin(value)
    except ValueError, TypeError:
        dropped["watch events with an unknown date origin, kept without one"] += 1
        return None


def _place(value: object) -> WatchPlace | None:
    try:
        return WatchPlace(value)
    except (ValueError, TypeError):
        return None


def _place_and_service(db: Session, row: dict, dropped: Counter[str]) -> tuple[WatchPlace | None, int | None]:
    """A watch's place and streaming service from the file (item 66). A service the
    server doesn't know is added under TMDB's own name when TMDB lists its id; when TMDB
    doesn't list it (or can't be asked), the watch's place becomes "other" and the count says why."""
    if row.get("place") is None:
        return None, None
    place = _place(row.get("place"))
    if place is None:
        dropped["watch places not understood"] += 1
        return None, None
    if place != WatchPlace.streaming:
        return place, None
    return _streaming_service(db, row, dropped)


def _streaming_service(db: Session, row: dict, dropped: Counter[str]) -> tuple[WatchPlace, int | None]:
    """A streaming watch's service: stored under TMDB's own name, never the file's (the row is shared
    by every account). A watch whose service is unusable, unlisted or unanswered is kept as "other"."""
    provider_id = row.get("provider_id")
    if isinstance(provider_id, bool) or not isinstance(provider_id, int) or provider_id < 1:
        dropped["streaming watches without a usable service"] += 1
        return WatchPlace.other, None
    try:
        listed = store_provider(db, provider_id, "")
    except ProviderListUnavailable:
        dropped["watches on a service TMDB could not be asked about"] += 1
        return WatchPlace.other, None
    if listed is None:
        dropped["watches on a service TMDB does not list"] += 1
        return WatchPlace.other, None
    return WatchPlace.streaming, provider_id


def _event_key(row: dict, dropped: Counter[str]) -> tuple | None:
    """(season, episode, watched_at) of an exported watch event, both numbers
    None for a film's; None (and counted in ``dropped``) when a number or the
    date is unusable. A date without a time zone is UTC."""
    season, episode = row.get("season"), row.get("episode")
    if season is None and episode is None:
        season_no = episode_no = None
    else:
        season_no, episode_no = season_number(season), episode_number(episode)
        if season_no is None or episode_no is None:
            dropped["watch events without a usable number"] += 1
            return None
    watched_at = utc_stamp(row.get("watched_at"))
    if watched_at is None:
        dropped["watch events without a date"] += 1
        return None
    return season_no, episode_no, watched_at


def _event_fields(db: Session, row: dict, key: tuple, *, dropped: Counter[str]) -> dict:
    """The columns of the WatchEvent an exported row makes, beside its entry."""
    season_no, episode_no, watched_at = key
    place, provider_id = _place_and_service(db, row, dropped)
    return {
        "season": season_no,
        "episode": episode_no,
        "watched_at": watched_at,
        "rating": rating_of(row, dropped),
        "is_initial": True if row.get("is_first_watch") is True else None,
        "utc_offset_minutes": _utc_offset(row.get("utc_offset_minutes")),
        "date_origin": _origin(row.get("date_origin"), dropped),
        "place": place,
        "provider_id": provider_id,
    }


def _watched_at(value: object, dropped: Counter[str]) -> datetime:
    """An episode watch's moment in UTC. An unreadable one is kept at the import's
    own time, and counted."""
    when = utc_stamp(value)
    if when is None:
        dropped["episode watches with an unreadable date, kept with the import time"] += 1
        return datetime.now(UTC)
    return when


class WatchImport:
    """The watches of one library import pass; what it drops is counted in ``dropped``."""

    def __init__(self, db: Session, run: ImportRun, dropped: Counter[str]) -> None:
        self.db = db
        self.run = run
        self.dropped = dropped

    def episodes(self, item_id: int, rows: object) -> int:
        """Add the export's episode watches the entry doesn't have yet and return
        how many. No commit."""
        seen = {
            (season, episode)
            for season, episode in self.db.query(EpisodeWatch.season, EpisodeWatch.episode).filter(
                EpisodeWatch.media_item_id == item_id
            )
        }
        before = len(seen)
        for row in json_objects(rows):
            key = (season_number(row.get("season")), episode_number(row.get("episode")))
            if None in key:
                self.dropped["episode watches without a usable number"] += 1
                continue
            if key in seen:
                continue
            seen.add(key)
            self.db.add(self._episode(item_id, key, row))
        return len(seen) - before

    def _episode(self, item_id: int, key: tuple, row: dict) -> EpisodeWatch:
        place, provider_id = _place_and_service(self.db, row, self.dropped)
        return EpisodeWatch(
            media_item_id=item_id,
            season=key[0],
            episode=key[1],
            rating=rating_of(row, self.dropped),
            watched_at=_watched_at(row.get("watched_at"), self.dropped),
            utc_offset_minutes=_utc_offset(row.get("utc_offset_minutes")),
            date_origin=_origin(row.get("date_origin"), self.dropped),
            place=place,
            provider_id=provider_id,
        )

    def events(self, item_id: int, rows: object) -> int:
        """Add the export's watch events the entry doesn't have yet and return
        how many. An event is the same when entry, season, episode and watched_at
        are, counted as a multiset: the n-th file row with one key is added only
        when the entry has fewer than n events with it. So importing the same file
        twice adds nothing, and two watches the file holds at the same moment (TV
        Time stamps a rewatch without its own date with the first watch's) both
        survive. A film's event has no season or episode. Each event added takes
        one of the import's rewatches (MAX_IMPORT_REWATCHES in all, not per entry);
        one over that is dropped and counted. A scope has one first watch: a file's
        first watch for a scope that already has one (the entry's own, or an earlier
        row of this file) is kept as a rewatch, and the existing first watch stays.
        No commit."""
        existing = Counter(
            tuple(row)
            for row in self.db.query(WatchEvent.season, WatchEvent.episode, WatchEvent.watched_at).filter(
                WatchEvent.media_item_id == item_id
            )
        )
        initial_scopes = {
            tuple(row)
            for row in self.db.query(WatchEvent.season, WatchEvent.episode).filter(
                WatchEvent.media_item_id == item_id, WatchEvent.is_initial.is_(True)
            )
        }
        in_file: Counter[tuple] = Counter()
        added = 0
        for row in json_objects(rows):
            key = _event_key(row, self.dropped)
            if key is None:
                continue
            in_file[key] += 1
            if in_file[key] <= existing[key]:
                continue
            if self.run.rewatches_left <= 0:
                self.dropped["watch events over the import limit"] += 1
                continue
            self.run.rewatches_left -= 1
            fields = _event_fields(self.db, row, key, dropped=self.dropped)
            if fields["is_initial"]:
                if key[:2] in initial_scopes:
                    fields["is_initial"] = None  # the scope already has its first watch: this one is a rewatch
                else:
                    initial_scopes.add(key[:2])
            self.db.add(WatchEvent(media_item_id=item_id, **fields))
            added += 1
        return added

    def seasons(self, item_id: int, rows: object) -> int:
        """Add the export's season grades the account doesn't have yet and return
        how many. An existing grade wins (same "never overwrite" rule as the
        entry's own rating); a malformed row is skipped. No commit."""
        seen = {s for (s,) in self.db.query(SeasonRating.season).filter(SeasonRating.media_item_id == item_id)}
        before = len(seen)
        for row in json_objects(rows):
            season, rating = season_number(row.get("season")), valid_rating(row.get("rating"))
            if season is None or rating is None:
                self.dropped["season ratings without a usable season or rating"] += 1
                continue
            if season in seen:
                continue
            seen.add(season)
            self.db.add(SeasonRating(media_item_id=item_id, season=season, rating=rating))
        return len(seen) - before
