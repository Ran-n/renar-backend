#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 16:07:59.351553
Revised: 2026/12/01 10:28:45.841679

Request bounds: every numeric field a client sends is limited to what the
column can store, and a crop box must lie inside the image."""

import pytest
from pydantic import ValidationError

from renar_backend.models import MediaType
from renar_backend.schemas import (
    MAX_EPISODE_NUMBER,
    MAX_EPISODES_WATCHED,
    MAX_RUNTIME_MINUTES,
    MAX_SEASON_NUMBER,
    MAX_TOTAL_EPISODES,
    PG_INT32_MAX,
    CommentCreate,
    CropBox,
    LibraryEntryCreate,
    LibraryEntryUpdate,
    ListItemCreate,
)


def _entry(**extra):
    return LibraryEntryCreate(media_type=MediaType.film, title="Heat", **extra)


def _refused(build) -> None:
    with pytest.raises(ValidationError):
        build()


# ---------------------------------------------------------------------------
# LibraryEntryCreate: the upper bound is the column's range, the lower is 0
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("field", "limit"),
    [
        ("tmdb_id", PG_INT32_MAX),
        ("runtime_minutes", MAX_RUNTIME_MINUTES),
        ("total_episodes", MAX_TOTAL_EPISODES),
        ("current_season", MAX_SEASON_NUMBER),
        ("current_episode", MAX_EPISODE_NUMBER),
        ("episodes_watched", MAX_EPISODES_WATCHED),
    ],
)
def test_library_entry_create_accepts_the_limit_and_refuses_one_past_it(field, limit):
    assert getattr(_entry(**{field: limit}), field) == limit
    _refused(lambda: _entry(**{field: limit + 1}))


@pytest.mark.parametrize(
    "field",
    ["runtime_minutes", "total_episodes", "current_season", "current_episode", "episodes_watched"],
)
def test_library_entry_create_refuses_a_negative_count(field):
    _refused(lambda: _entry(**{field: -1}))


# ---------------------------------------------------------------------------
# LibraryEntryUpdate: a relink tmdb_id must be a real positive id
# ---------------------------------------------------------------------------


def test_library_entry_update_refuses_a_zero_or_overflowing_tmdb_id():
    assert LibraryEntryUpdate(tmdb_id=PG_INT32_MAX).tmdb_id == PG_INT32_MAX
    _refused(lambda: LibraryEntryUpdate(tmdb_id=0))
    _refused(lambda: LibraryEntryUpdate(tmdb_id=PG_INT32_MAX + 1))


@pytest.mark.parametrize(
    ("field", "limit"),
    [
        ("current_season", MAX_SEASON_NUMBER),
        ("current_episode", MAX_EPISODE_NUMBER),
        ("episodes_watched", MAX_EPISODES_WATCHED),
    ],
)
def test_library_entry_update_bounds_its_progress_numbers(field, limit):
    assert getattr(LibraryEntryUpdate(**{field: limit}), field) == limit
    _refused(lambda: LibraryEntryUpdate(**{field: limit + 1}))
    _refused(lambda: LibraryEntryUpdate(**{field: -1}))


# ---------------------------------------------------------------------------
# ListItemCreate and CommentCreate: tmdb_id fits the integer column
# ---------------------------------------------------------------------------


def test_list_item_refuses_a_tmdb_id_past_the_integer_column():
    assert ListItemCreate(media_type=MediaType.film, tmdb_id=PG_INT32_MAX).tmdb_id == PG_INT32_MAX
    _refused(lambda: ListItemCreate(media_type=MediaType.film, tmdb_id=PG_INT32_MAX + 1))


def test_comment_refuses_a_tmdb_id_and_scope_past_their_limits():
    base = {"media_type": MediaType.tv_show, "text": "hi"}
    assert CommentCreate(**base, tmdb_id=PG_INT32_MAX, season=MAX_SEASON_NUMBER).tmdb_id == PG_INT32_MAX
    _refused(lambda: CommentCreate(**base, tmdb_id=PG_INT32_MAX + 1))
    _refused(lambda: CommentCreate(**base, season=MAX_SEASON_NUMBER + 1))
    _refused(lambda: CommentCreate(**base, episode=MAX_EPISODE_NUMBER + 1))


# ---------------------------------------------------------------------------
# CropBox: fractions in 0..1, and the box must lie inside the image
# ---------------------------------------------------------------------------


def test_a_crop_box_that_fills_the_image_is_accepted():
    box = CropBox(x=0, y=0, w=1, h=1)
    assert (box.x, box.y, box.w, box.h) == (0, 0, 1, 1)


def test_a_crop_box_that_ends_exactly_at_the_edge_is_accepted():
    CropBox(x=0.25, y=0.5, w=0.75, h=0.5)


def test_a_crop_box_within_float_rounding_of_the_edge_is_accepted():
    # the frontend sends fractions computed in floating point; a sum a hair
    # over 1 from rounding alone is still inside the image
    CropBox(x=0.1, y=0.1, w=0.9 + 1e-12, h=0.9)


@pytest.mark.parametrize(
    "box",
    [
        {"x": 0.5, "y": 0, "w": 0.6, "h": 0.5},  # runs past the right edge
        {"x": 0, "y": 0.5, "w": 0.5, "h": 0.6},  # runs past the bottom edge
    ],
)
def test_a_crop_box_that_runs_past_an_edge_is_refused(box):
    _refused(lambda: CropBox(**box))


def test_a_crop_box_with_zero_size_is_refused():
    _refused(lambda: CropBox(x=0, y=0, w=0, h=1))
