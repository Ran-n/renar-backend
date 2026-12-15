#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:34:35.100706
Revised: 2026/12/14 04:34:35.100706

Errors the social writes raise for the routers to answer.
"""


class TargetGone(LookupError):
    """The thing a social write names (a comment, a review, a user) was deleted meanwhile. Routers answer 404."""
