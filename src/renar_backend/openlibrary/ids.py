#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:26.998152
Revised: 2026/12/14 04:45:26.998152

Open Library's ids, as the one place their shapes are written: a work ends in
W, an author in A, an edition in M (items 72, 75). Kept free of imports so the
schemas, the Wikidata links and the mapping can all use it.
"""

import re

WORK_ID = re.compile(r"OL[1-9]\d{0,15}W", re.ASCII)
AUTHOR_ID = re.compile(r"OL[1-9]\d{0,15}A", re.ASCII)
EDITION_ID = re.compile(r"OL[1-9]\d{0,15}M", re.ASCII)
