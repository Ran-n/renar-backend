#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:52.536366
Revised: 2026/12/15 02:31:19.127503

Episode runtimes (item 62): one reading of a runtime from a provider payload,
shared by the TMDB and TheTVDB episode writers.
"""

from ..schemas.common import MAX_RUNTIME_MINUTES


def positive_minutes(value: object) -> int | None:
    """A runtime in whole minutes, or None when it is missing or not a positive
    number. An episode can't last 0 minutes, so 0 and negatives mean "unknown"
    (the same rule as the episodes.runtime_minutes check)."""
    if isinstance(value, bool) or not isinstance(value, (int, float)) or value != value:  # NaN
        return None
    if not 0 < value <= MAX_RUNTIME_MINUTES:  # past it, a provider's error, not a runtime
        return None
    return round(value) or None
