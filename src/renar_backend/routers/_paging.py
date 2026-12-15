#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:26:54.201841
Revised: 2026/12/14 04:26:54.201841

Paging defaults shared by the list endpoints.
"""

# The page a list endpoint returns when its `limit` is omitted: the library, follow, block and list
# pages all use it, so an omitted limit never returns a whole list in one response.
DEFAULT_LIST_LIMIT = 60
