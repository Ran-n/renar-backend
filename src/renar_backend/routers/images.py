#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.011640
Revised: 2026/12/14 02:50:16.495453

Serve files from the content-addressed image store.
"""

import re

from fastapi import APIRouter, HTTPException, status
from fastapi.responses import FileResponse

from ..media.storage import image_path

router = APIRouter(prefix="/images", tags=["images"])

HASH_RE = re.compile(r"[0-9a-f]{64}")
_PNG = b"\x89PNG\r\n\x1a\n"
_JPEG = b"\xff\xd8\xff"


def sniff_media_type(head: bytes) -> str:
    """The type of an image from its first bytes (the store keeps the bytes as
    the catalog sent them, so the name says nothing about the type)."""
    if head.startswith(_PNG):
        return "image/png"
    if head.startswith(b"RIFF") and head[8:12] == b"WEBP":
        return "image/webp"
    if head.startswith(_JPEG):
        return "image/jpeg"
    return "application/octet-stream"


@router.get("/{hash_}")
def get_image(hash_: str):
    if not HASH_RE.fullmatch(hash_):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    path = image_path(hash_)
    if not path.is_file():
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    with path.open("rb") as image:
        media_type = sniff_media_type(image.read(12))
    # content-addressed => immutable => cache aggressively
    return FileResponse(path, media_type=media_type, headers={"Cache-Control": "public, max-age=31536000, immutable"})
