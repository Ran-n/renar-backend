#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:18:51.091003
Revised: 2026/12/21 00:00:46.753641

Streaming services for the watch place picker (item 66).
"""

from pydantic import BaseModel


class StreamingProviderOut(BaseModel):
    """One platform: its id, its name and its logo (null when the catalog has none). `own` names the ones that are no
    streaming service ("disc", "jellyfin", "pirated"…), for the app's own icon and translation."""

    id: int
    name: str
    logo_url: str | None = None
    own: str | None = None
