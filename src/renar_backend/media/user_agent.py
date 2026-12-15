#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:41:49.197704
Revised: 2026/12/14 03:00:17.441233

The User-Agent Renar sends to open data services that ask API clients to
identify themselves (Open Library, Wikidata): the app's name, version and
site, never a personal address.
"""

import functools

from ..backend_version import backend_version

SITE_URL = "https://renar.breren.com"


@functools.cache
def renar_user_agent() -> str:
    """``Renar/<version> (+<site>)``, computed once on first use."""
    return f"Renar/{backend_version()} (+{SITE_URL})"
