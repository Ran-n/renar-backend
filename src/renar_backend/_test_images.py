#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 14:46:48.437502
Revised: 2026/12/11 18:07:58.019445

Test-only PNG answers for the fixed covers and posters (_test_upstreams.py, _test_tmdb.py): a small solid
picture per id, so two of them look different. Test-only: the production app never loads this module.
"""

import struct
import zlib


def png_bytes(cover_id: int, colour: tuple[int, int, int] | None = None) -> bytes:
    """A small solid cover, its colour set by the cover id (or the given colour), so two covers look different."""
    width, height = 60, 90
    rgb = bytes(colour or ((cover_id * 37) % 200 + 30, (cover_id * 71) % 200 + 30, (cover_id * 13) % 200 + 30))
    raw = b"".join(b"\x00" + rgb * width for _ in range(height))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
