#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 23:01:45.313110
Revised: 2026/12/01 10:28:41.759960

The query string that names one title: its media type plus the TMDB id, or
the title text for a title TMDB doesn't know. Shared by the review and rating
routes, which all address a title this way.
"""

from dataclasses import dataclass

from ..models import MediaType


@dataclass(frozen=True)
class TitleQuery:
    """Which title a request is about. A dataclass so an endpoint takes one
    parameter object (FastAPI reads the fields as query parameters)."""

    media_type: MediaType
    tmdb_id: int | None = None
    title: str | None = None
