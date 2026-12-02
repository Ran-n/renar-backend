#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:18:51.091003
Revised: 2026/12/01 10:18:51.091003

Streaming services for the watch place picker (item 66).
"""

from pydantic import BaseModel


class StreamingProviderOut(BaseModel):
    """One streaming service: TMDB's provider id, its name and its logo (null when TMDB has none)."""

    id: int
    name: str
    logo_url: str | None = None
