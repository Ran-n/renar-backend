#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:53.543370
Revised: 2026/11/30 00:50:20.291279

Premium palette schemas.
"""

from pydantic import BaseModel

# ---------- premium ----------


class PaletteOut(BaseModel):
    """Shape returned by GET /premium/palette: the hex colors (`#RRGGBB`)
    the premium color pickers offer."""

    colors: list[str]
