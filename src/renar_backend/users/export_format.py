#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:06:10.172793
Revised: 2026/11/25 10:25:52.246184

How a personal-data export writes a date, an image and a title, the same in
every file of the archive.
"""

from datetime import datetime

from ..models import Image, Title


def iso(dt: datetime | None) -> str | None:
    return dt.isoformat() if dt else None


def image_ref(image: Image | None) -> str | None:
    """Where the archive holds an uploaded image, or where one picked from
    TMDB came from."""
    if image is None:
        return None
    return image.source_url or f"images/{image.hash}.jpg"


def title_ref(title: Title | None) -> dict:
    return {
        "title": title.title if title else None,
        "tmdb_id": title.tmdb_id if title else None,
        "media_type": title.media_type.value if title else None,
    }
