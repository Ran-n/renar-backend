#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:53.854209
Revised: 2026/12/10 05:47:32.956516

Stats and ranking response schemas.
"""

from pydantic import BaseModel

# ---------- stats ----------


class MostWatchedShowOut(BaseModel):
    """One row of StatsOut.most_watched_shows."""

    title: str
    episodes: int
    minutes: int
    poster_url: str | None = None


class GenreCountOut(BaseModel):
    """One row of StatsOut.top_genres."""

    genre: str
    count: int


class StatsOut(BaseModel):
    """Shape returned by GET /stats. Dict-valued fields are keyed by a
    label: `rating_distribution` by decile ("1-10" … "91-100"),
    `activity_by_weekday` by English weekday name, `by_status` and `by_type`
    by the WatchStatus / MediaType value. Keys with no entries are left out."""

    total_watch_minutes: int
    film_minutes: int
    tv_minutes: int
    films_watched: int
    episodes_watched: int
    shows_completed: int
    shows_watching: int
    total_items: int
    favorites: int
    # books (item 74): finished readings (rereads included), books being
    # read, and pages read (every book's pages_read, plus each reread's pages)
    books_read: int = 0
    books_reading: int = 0
    pages_read: int = 0
    avg_rating: int | None = None
    rating_distribution: dict[str, int]
    episodes_last_7_days: int
    episodes_last_30_days: int
    current_streak_days: int
    longest_streak_days: int
    most_active_day: str | None = None
    activity_by_weekday: dict[str, int]
    most_watched_shows: list[MostWatchedShowOut]
    by_status: dict[str, int]
    by_type: dict[str, int]
    top_genres: list[GenreCountOut]


class RankingMetricOut(BaseModel):
    """One leaderboard the frontend can offer — shape of each item in
    GET /stats/ranking/metrics. `unit` is "minutes" or "count"."""

    key: str
    label: str
    unit: str


class RankingOut(BaseModel):
    """Shape returned by GET /stats/ranking: the selected metric's standing
    plus every available metric. `percentile` is None while nobody counts
    toward the total (no confirmed users yet)."""

    metric: str
    label: str
    unit: str
    rank: int
    total_users: int
    value: int
    percentile: float | None = None
    metrics: list[RankingMetricOut]
