#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.291492
Revised: 2026/12/10 20:38:09.291492

The TMDB payload mappers behind the catalog (item 85): result rows skip
nameless entries and honour the limit; a series' runtime falls back to its
last episode; a film carries its own runtime and no episode count.
"""

from renar_backend.routers import _catalog_map as catalog_map


def test_map_results_skips_result_without_title_or_name():
    """Results without a 'name' or 'title' field are dropped."""
    raw = [
        {"id": 1},
        {"id": 2, "name": "Good Show", "first_air_date": "2021-01-01", "vote_average": 7.5, "vote_count": 500},
    ]
    results = catalog_map.map_results(raw)
    assert len(results) == 1
    assert results[0]["tmdb_id"] == 2


def test_map_results_respects_limit():
    raw = [{"id": i, "name": f"Show {i}"} for i in range(30)]
    assert len(catalog_map.map_results(raw, limit=5)) == 5


def test_map_details_tv_runtime_from_last_episode_to_air():
    """When episode_run_time is empty, runtime comes from last_episode_to_air."""
    data = {
        "episode_run_time": [],
        "last_episode_to_air": {"runtime": 47},
        "number_of_episodes": 10,
        "number_of_seasons": 1,
        "seasons": [],
    }
    result = catalog_map.map_details("tv_show", 1, data)
    assert result["runtime_minutes"] == 47


def test_map_details_film_sets_runtime():
    data = {"title": "The Film", "release_date": "2021-01-01", "runtime": 130}
    result = catalog_map.map_details("film", 1, data)
    assert result["runtime_minutes"] == 130
    assert result["total_episodes"] is None
