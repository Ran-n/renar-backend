#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.713668
Revised: 2026/12/14 04:46:11.158899

Watch-time and library statistics for the current user.
"""

import logging
from collections import Counter
from dataclasses import dataclass, field
from datetime import UTC, date, datetime, timedelta, timezone
from typing import Annotated, NamedTuple

from fastapi import APIRouter, Depends, HTTPException, Query
from sqlalchemy import and_, func, or_, select
from sqlalchemy.orm import Session

from ..catalog.book_stats import book_rereads, whole_item_finishes
from ..catalog.titles import WITH_TITLE_GENRES
from ..catalog.watch_corrections import corrections_by_item
from ..constants import DEFAULT_EPISODE_RUNTIME, DEFAULT_FILM_RUNTIME, MAX_UTC_OFFSET_MINUTES
from ..database import get_db
from ..models import AppCounters, DateOrigin, EpisodeWatch, LibraryEntry, MediaType, User, WatchStatus
from ..schemas import RankingMetricOut, RankingOut, StatsOut
from ..users.auth import get_current_user, require_premium
from ..users.premium import feature_enabled

router = APIRouter(prefix="/stats", tags=["stats"])
_log = logging.getLogger(__name__)

# Watches whose date is a guess (a bulk mark, or an import with no date) don't make a
# streak, a weekday or a recent day (item 61). Totals and watch time count them.
ACTIVITY_EXCLUDED_ORIGINS = frozenset({DateOrigin.bulk, DateOrigin.assumed})


def _runtime_or_default(runtime_minutes: int | None, default: int) -> int:
    """`runtime_minutes or default` looks equivalent but is wrong: an
    explicit 0 (a real, schema-allowed value) is falsy in Python, so `or`
    would silently substitute the default. Only None means "unknown" — mirrors
    the trigger SQL's COALESCE(runtime_minutes, default), which is NULL-only."""
    return default if runtime_minutes is None else runtime_minutes


def _as_utc(dt: datetime) -> datetime:
    """watched_at is timezone-aware in Postgres, but a naive value (e.g. one
    set in Python before the row round-trips) is taken as UTC."""
    return dt if dt.tzinfo else dt.replace(tzinfo=UTC)


def _local(watched_at: datetime, offset: int | None, fallback: int) -> datetime:
    """The wall-clock time a watch was seen on: its own offset from UTC when
    it has one, else the caller's `fallback` (item 59). Old watches, imports
    and apps that send no offset take the fallback, which is 0 (UTC) today."""
    minutes = fallback if offset is None else offset
    return _as_utc(watched_at).astimezone(timezone(timedelta(minutes=minutes)))


def _streaks(days: list[date], today: date) -> tuple[int, int]:
    """(current, longest) streak of consecutive days with at least one episode.
    `today` is the caller's local today, so a streak is alive until the end of
    the caller's day, not the UTC day."""
    if not days:
        return 0, 0
    longest = run = 1
    for prev, cur in zip(days, days[1:], strict=False):
        run = run + 1 if (cur - prev).days == 1 else 1
        longest = max(longest, run)
    current = 0
    if (today - days[-1]).days <= 1:  # streak still alive today or as of yesterday
        current = 1
        for prev, cur in zip(reversed(days[:-1]), reversed(days[1:]), strict=False):
            if (cur - prev).days == 1:
                current += 1
            else:
                break
    return current, longest


class _Clock(NamedTuple):
    """The request's instant and the caller's UTC offset (minutes east)."""

    now: datetime
    utc_offset: int


@dataclass(frozen=True)
class _LibraryExtras:
    """What the stats read beside the entries: each show's watch-time
    corrections and each book's rereads, keyed by entry id."""

    corrections: dict[int, int]
    rereads: dict[int, int] = field(default_factory=dict)


@dataclass
class _LibraryTally:
    """What the library alone says: minutes, counts, ratings and genres."""

    film_minutes: int = 0
    tv_minutes: int = 0
    films_watched: int = 0
    episodes_watched: int = 0
    shows_completed: int = 0
    shows_watching: int = 0
    favorites: int = 0
    books_read: int = 0
    books_reading: int = 0
    pages_read: int = 0
    genre_counter: Counter[str] = field(default_factory=Counter)
    ratings: list[int] = field(default_factory=list)
    episodes_per_item: Counter[int] = field(default_factory=Counter)


def _tally_film(tally: _LibraryTally, item: LibraryEntry) -> None:
    if item.status == WatchStatus.completed:
        tally.films_watched += 1
        tally.film_minutes += _runtime_or_default(item.runtime_minutes, DEFAULT_FILM_RUNTIME)


def _tally_show(tally: _LibraryTally, item: LibraryEntry, correction: int) -> None:
    if item.status == WatchStatus.completed:
        tally.shows_completed += 1
    elif item.status == WatchStatus.watching:
        tally.shows_watching += 1
    eps = item.episodes_watched or 0
    # a completed show with no per-episode tracking counts in full
    if item.status == WatchStatus.completed and eps == 0 and item.total_episodes:
        eps = item.total_episodes
    tally.episodes_watched += eps
    tally.episodes_per_item[item.id] = eps
    tally.tv_minutes += eps * _runtime_or_default(item.runtime_minutes, DEFAULT_EPISODE_RUNTIME) + correction


def _tally_book(tally: _LibraryTally, item: LibraryEntry, rereads: int) -> None:
    """A book adds no watch time (it has none): it counts as read (once per
    finish, rereads included), as being read, and by its pages. A reread adds
    the whole book's pages again; the first read is the pages read so far."""
    if item.status == WatchStatus.completed:
        tally.books_read += 1 + rereads
    elif item.status == WatchStatus.watching:
        tally.books_reading += 1
    tally.pages_read += item.pages_read + rereads * (item.pages_total or 0)


def _tally_library(items: list[LibraryEntry], extras: _LibraryExtras) -> _LibraryTally:
    tally = _LibraryTally()
    for item in items:
        if item.is_favorite:
            tally.favorites += 1
        if item.rating:
            tally.ratings.append(item.rating)
        tally.genre_counter.update(item.genres)
        match item.media_type:
            case MediaType.film:
                _tally_film(tally, item)
            case MediaType.tv_show:
                _tally_show(tally, item, extras.corrections.get(item.id, 0))
            case MediaType.book:
                _tally_book(tally, item, extras.rereads.get(item.id, 0))
            case _:
                raise ValueError(f"no stats rule for media type {item.media_type!r}")
    return tally


@dataclass
class _ActivityTally:
    """What the per-episode watch history says: recent counts, weekdays, days."""

    episodes_last_7_days: int = 0
    episodes_last_30_days: int = 0
    weekday_counter: Counter[str] = field(default_factory=Counter)
    watch_days: set[date] = field(default_factory=set)


def _tally_activity(
    watches: list[tuple[datetime, int | None, DateOrigin | None]], now: datetime, utc_offset: int
) -> _ActivityTally:
    """`watches` are (watched_at, the watch's own offset or None). Weekdays and
    days are the local ones; the 7 and 30 day counts are rolling windows of
    24-hour periods ending now, so they are the same whatever the offsets."""
    week_ago = now - timedelta(days=7)
    month_ago = now - timedelta(days=30)
    tally = _ActivityTally()
    for watched_at, offset, origin in watches:
        if origin in ACTIVITY_EXCLUDED_ORIGINS:
            continue
        ts = _as_utc(watched_at)
        local = _local(ts, offset, utc_offset)
        tally.watch_days.add(local.date())
        tally.weekday_counter[local.strftime("%A")] += 1
        if ts >= week_ago:
            tally.episodes_last_7_days += 1
        if ts >= month_ago:
            tally.episodes_last_30_days += 1
    return tally


def _most_watched_shows(
    items_by_id: dict[int, LibraryEntry], episodes_per_item: Counter[int], corrections: dict[int, int]
) -> list[dict]:
    most_watched = []
    for item_id, count in episodes_per_item.most_common(20):
        if count == 0:
            continue
        item = items_by_id[item_id]
        most_watched.append({
            "title": item.title,
            "episodes": count,
            "minutes": count * _runtime_or_default(item.runtime_minutes, DEFAULT_EPISODE_RUNTIME)
            + corrections.get(item_id, 0),
            "poster_url": item.poster_url,
        })
    return most_watched


def _rating_distribution(ratings: list[int]) -> Counter[str]:
    """How many ratings fall in each decile label such as "61-70"."""
    distribution: Counter[str] = Counter()
    for r in ratings:
        bucket_start = ((r - 1) // 10) * 10 + 1
        bucket_end = min(bucket_start + 9, 100)
        distribution[f"{bucket_start}-{bucket_end}"] += 1
    return distribution


@dataclass(frozen=True)
class _Watches:
    """(watched_at, its own offset or None, how its date came about) of every
    episode watch, and of every finished book or film: a finish is a streak
    day like an episode, but no episode."""

    episodes: list[tuple[datetime, int | None, DateOrigin | None]]
    finishes: list[tuple[datetime, int | None, DateOrigin | None]] = field(default_factory=list)


def _stats_payload(items: list[LibraryEntry], watches: _Watches, extras: _LibraryExtras, *, clock: _Clock) -> dict:
    items_by_id = {item.id: item for item in items}
    library = _tally_library(items, extras)
    activity = _tally_activity(watches.episodes, clock.now, clock.utc_offset)
    activity.watch_days |= _tally_activity(watches.finishes, clock.now, clock.utc_offset).watch_days
    today = _local(clock.now, None, clock.utc_offset).date()
    current_streak, longest_streak = _streaks(sorted(activity.watch_days), today)
    corrections = extras.corrections
    ratings = library.ratings
    return {
        "total_watch_minutes": library.film_minutes + library.tv_minutes,
        "film_minutes": library.film_minutes,
        "tv_minutes": library.tv_minutes,
        "films_watched": library.films_watched,
        "episodes_watched": library.episodes_watched,
        "shows_completed": library.shows_completed,
        "shows_watching": library.shows_watching,
        "total_items": len(items),
        "favorites": library.favorites,
        "books_read": library.books_read,
        "books_reading": library.books_reading,
        "pages_read": library.pages_read,
        "avg_rating": round(sum(ratings) / len(ratings)) if ratings else None,
        "rating_distribution": dict(sorted(_rating_distribution(ratings).items())),
        "episodes_last_7_days": activity.episodes_last_7_days,
        "episodes_last_30_days": activity.episodes_last_30_days,
        "current_streak_days": current_streak,
        "longest_streak_days": longest_streak,
        "most_active_day": activity.weekday_counter.most_common(1)[0][0] if activity.weekday_counter else None,
        "activity_by_weekday": dict(activity.weekday_counter),
        "most_watched_shows": _most_watched_shows(items_by_id, library.episodes_per_item, corrections),
        "by_status": dict(Counter(item.status.value for item in items)),
        "by_type": dict(Counter(item.media_type.value for item in items)),
        "top_genres": [{"genre": g, "count": c} for g, c in library.genre_counter.most_common(20)],
    }


@router.get("", response_model=StatsOut)
def get_stats(
    utc_offset: Annotated[int, Query(ge=-MAX_UTC_OFFSET_MINUTES, le=MAX_UTC_OFFSET_MINUTES)] = 0,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Watch statistics. `utc_offset` (minutes east of UTC, default 0) is the
    caller's clock for watches that don't carry their own offset."""
    items: list[LibraryEntry] = (
        db.query(LibraryEntry).options(*WITH_TITLE_GENRES).filter(LibraryEntry.user_id == user.id).all()
    )
    # only the needed columns are used below — selecting them skips ORM
    # hydration of every watch row, which dominated this endpoint's time
    episodes = [
        tuple(row)
        for row in db.execute(
            select(EpisodeWatch.watched_at, EpisodeWatch.utc_offset_minutes, EpisodeWatch.date_origin)
            .join(LibraryEntry, EpisodeWatch.media_item_id == LibraryEntry.id)
            .where(LibraryEntry.user_id == user.id)
        )
    ]
    watches = _Watches(episodes, whole_item_finishes(db, user.id))
    extras = _LibraryExtras(corrections_by_item(db, user.id), book_rereads(db, user.id))
    return _stats_payload(items, watches, extras, clock=_Clock(datetime.now(UTC), utc_offset))


@dataclass(frozen=True)
class RankingMetric:
    """One leaderboard: a display label, the unit its value is in (so the
    frontend knows how to format it), and the indexed User column a Postgres
    trigger keeps current (see migration a7c2e9f4b816 — total_watch_minutes
    is maintained atomically by the database itself, in the same transaction
    as the row that changed it, not by application code remembering to call
    a recompute function after every write. That "remember to call it"
    pattern is exactly the drift risk docs/design-decisions.md's
    stored-aggregate rule exists to rule out — see ALLOWED_AGGREGATES).

    Add an entry here to add a new ranking: it needs its own indexed User
    column plus a migration-level trigger to maintain it — there's no
    Python-level write path to hook, by design."""

    key: str
    label: str
    unit: str  # "minutes" | "count"
    attr: str  # name of the persisted, trigger-maintained column on User


# Every metric ranks watch time, which books don't have: reading adds nothing
# to a ranking (a reading metric would need its own column and trigger).
RANKING_METRICS: dict[str, RankingMetric] = {
    m.key: m
    for m in [
        RankingMetric("watch_time", "Total watch time", "minutes", "total_watch_minutes"),
    ]
}


def _compute_ranking(db: Session, user: User, ranking_metric: RankingMetric) -> dict:
    """Where `user` stands on this metric. `ahead` is one conditional-count
    query — no scan of anyone's library, including the viewer's own, since
    the column is already kept current by a database trigger, not computed
    here. `total_users` is a single-row lookup (app_counters), not a
    COUNT(*) FROM users: COUNT(*) has no O(1) shortcut in Postgres — MVCC
    means every row's visibility must be checked regardless of indexing — so
    at real scale that would mean scanning the entire users table on every
    ranking request just to answer the denominator.

    Only email_confirmed, not banned users count, on both sides of this
    fraction (a banned account can't be competition) — a
    hand-registered throwaway account otherwise pads the "ahead of me" count
    and app_counters.total_users equally (see db_triggers.py's confirmed-only
    counter and TODO.md's ranking-exploit note). The viewing `user`
    doesn't have to be confirmed themselves to see their own (likely poor)
    standing — only who counts as competition is filtered."""
    column = getattr(User, ranking_metric.attr)
    own_value = getattr(user, ranking_metric.attr)
    ahead = (
        db.query(func.count(User.id))
        .filter(
            User.email_confirmed.is_(True),
            User.banned.is_(False),
            or_(
                column > own_value,
                and_(column == own_value, User.created_at < user.created_at),
            ),
        )
        .scalar()
    )
    total_users = db.query(AppCounters.total_users).filter(AppCounters.id == 1).scalar() or 0
    rank = ahead + 1
    return {
        "metric": ranking_metric.key,
        "label": ranking_metric.label,
        "unit": ranking_metric.unit,
        "rank": rank,
        "total_users": total_users,
        "value": own_value,
        "percentile": round(rank / total_users * 100, 1) if total_users else None,
    }


def _all_rankings(db: Session, user: User) -> list[dict]:
    """Every metric's ranking, ordered so the metric the user is best
    positioned on (smallest rank/total_users fraction) comes first."""
    rankings = [_compute_ranking(db, user, m) for m in RANKING_METRICS.values()]
    rankings.sort(key=lambda r: r["rank"] / r["total_users"] if r["total_users"] else 1)
    return rankings


@router.get("/ranking/metrics", response_model=list[RankingMetricOut])
def get_ranking_metrics(db: Session = Depends(get_db), user: User = Depends(require_premium)):
    """Which leaderboards exist, so the frontend can offer a metric picker
    without hardcoding the list."""
    if not feature_enabled("ranking"):
        raise HTTPException(status_code=403, detail="Ranking is currently disabled")
    return [{"key": r["metric"], "label": r["label"], "unit": r["unit"]} for r in _all_rankings(db, user)]


@router.get("/ranking", response_model=RankingOut)
def get_ranking(metric: str | None = None, db: Session = Depends(get_db), user: User = Depends(require_premium)):
    """Where a premium user stands against everyone else on the given metric —
    defaults to whichever metric they're best positioned on. Premium-gated at
    the router level — the frontend's locked card mirrors this, it doesn't
    enforce it.

    Bundles the full metrics list into the response too (as "metrics") so a
    single request is enough to render tabs plus the selected standing,
    instead of needing a round trip to /ranking/metrics first."""
    if not feature_enabled("ranking"):
        raise HTTPException(status_code=403, detail="Ranking is currently disabled")
    rankings = _all_rankings(db, user)
    if not rankings:
        raise HTTPException(status_code=404, detail="No ranking metrics configured")
    if metric is None:
        selected = rankings[0]
    else:
        selected = next((r for r in rankings if r["metric"] == metric), None)
        if selected is None:
            raise HTTPException(status_code=404, detail=f"Unknown ranking metric: {metric}")
    return {
        **selected,
        "metrics": [{"key": r["metric"], "label": r["label"], "unit": r["unit"]} for r in rankings],
    }
