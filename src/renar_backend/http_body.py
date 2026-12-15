#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:50:15.884961
Revised: 2026/12/14 18:06:26.222559

Reading an upstream body with a ceiling: pictures (IMAGE_MAX_BYTES, the one an
uploaded image may have: CustomPosterSet.image_b64's 8,000,000 base64
characters decode to 6 MB) and upstream JSON answers (JSON_MAX_BYTES). The
response must be streamed (opened with ``stream``, not ``get``): the bytes past
the ceiling are never read, so a body that keeps coming can't fill memory.
"""

import httpx

IMAGE_MAX_BYTES = 6_000_000
# The ceiling for an upstream JSON answer. The largest one Renar asks for is
# Open Library's editions list of a work (EDITIONS_CAP = 1000 records, a few
# KB each, so a few MB); Wikidata's answers are capped at 200 rows, about
# 100 KB. 8 MB holds the largest with room, and a body past it is not a
# normal answer.
JSON_MAX_BYTES = 8_000_000


class BodyTooLarge(Exception):
    """The body passed its limit; the rest of it was not read."""


def read_capped(resp: httpx.Response, limit: int | None = None) -> bytes:
    """The body of a streamed ``resp``, or BodyTooLarge as soon as it passes ``limit``
    (IMAGE_MAX_BYTES when not given; read at call time, so a test can lower it)."""
    if limit is None:
        limit = IMAGE_MAX_BYTES
    body = bytearray()
    for chunk in resp.iter_bytes():
        body += chunk
        if len(body) > limit:
            raise BodyTooLarge(limit)
    return bytes(body)
