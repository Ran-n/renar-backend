#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:52.536366
Revised: 2026/12/01 10:28:39.279644

Episode runtimes (item 62): one reading of a runtime from a provider payload,
shared by the TMDB and TheTVDB episode writers.
"""


def positive_minutes(value: object) -> int | None:
    """A runtime in whole minutes, or None when it is missing or not a positive
    number. An episode can't last 0 minutes, so 0 and negatives mean "unknown"
    (the same rule as the episodes.runtime_minutes check)."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    minutes = round(value)
    return minutes if minutes > 0 else None
