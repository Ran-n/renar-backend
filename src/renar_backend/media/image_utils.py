#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/16 00:00:00.000000
Revised: 2026/12/25 21:01:47.188375

Shared image-normalization helpers used by routers/auth.py and routers/media.py.

Centralizes the decode → (optional crop) → thumbnail → JPEG pipeline so that
both auth image uploads and media custom-poster/backdrop uploads go through
identical, tested processing code.
"""

import base64
import io
import logging
import threading

from fastapi import HTTPException, status
from PIL import Image as PILImage
from PIL import ImageOps

from ..schemas import CropBox

_log = logging.getLogger(__name__)

# The most each kind of picture is kept at; a larger one is scaled down to fit.
AVATAR_MAX = (256, 256)
BACKGROUND_MAX = (1280, 480)  # landscape banner: 8:3 aspect
POSTER_MAX = (800, 1200)  # w500-class 2:3 poster, generous headroom
BACKDROP_MAX = (1280, 720)  # w780-class 16:9 backdrop, generous headroom; episode stills too

# What phones, browsers and TMDB produce; everything else Pillow can open
# (PSD, EPS, TIFF, ...) is refused before any of its decoders runs.
_FORMATS = ("JPEG", "PNG", "WEBP", "GIF")
# A tiny file can declare a huge canvas (a 13000x13000 PNG is ~20 KB), and
# decoding allocates for the canvas. 50 Mpx fits the largest phone photos.
_MAX_PIXELS = 50_000_000
# A 50 Mpx picture takes some 300 MB while it is worked on: one at a time, the
# others wait, so a request gives its database connection back before it asks.
_DECODES_AT_ONCE = 1
_decoding = threading.BoundedSemaphore(_DECODES_AT_ONCE)
# What a corrupt, truncated or oversized image raises while Pillow decodes it.
# Anything else is a bug here and is not hidden behind a 422.
_DECODE_ERRORS = (OSError, SyntaxError, ValueError, PILImage.DecompressionBombError)


def _open_upright(raw: bytes) -> PILImage.Image:
    """Open `raw` as RGB, turned the way its EXIF orientation says: the saved
    JPEG carries no EXIF, so a phone photo would otherwise stay sideways."""
    img = PILImage.open(io.BytesIO(raw), formats=_FORMATS)
    if img.width * img.height > _MAX_PIXELS:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="That image is too large")
    return ImageOps.exif_transpose(img).convert("RGB")


def normalize_jpeg(
    raw: bytes,
    max_size: tuple[int, int],
    crop: CropBox | None = None,
) -> bytes:
    """Open `raw` as an image, optionally crop to the fractional region `crop`,
    downscale to fit within `max_size`, and return normalized JPEG bytes.

    Raises HTTP 422 if the bytes are not a valid image, or one of more than
    50 million pixels. `crop` is relative to the upright image.
    """
    with _decoding:
        return _normalized(raw, max_size, crop)


def _normalized(raw: bytes, max_size: tuple[int, int], crop: CropBox | None) -> bytes:
    try:
        img = _open_upright(raw)
        if crop is not None:
            w, h = img.size
            box = (
                round(crop.x * w),
                round(crop.y * h),
                round((crop.x + crop.w) * w),
                round((crop.y + crop.h) * h),
            )
            img = img.crop(box)
        img.thumbnail(max_size)
        out = io.BytesIO()
        img.save(out, format="JPEG", quality=85)
        return out.getvalue()
    except HTTPException:
        raise
    except _DECODE_ERRORS as exc:
        _log.debug("normalize_jpeg: could not process image (%s)", exc)
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Could not read that image file",
        ) from exc
    except Exception:
        _log.error("normalize_jpeg: unexpected failure while processing an image", exc_info=True)
        raise


def decode_b64_image(image_b64: str) -> bytes:
    """Decode a base64-encoded image upload; raises HTTP 422 on malformed input."""
    try:
        return base64.b64decode(image_b64)
    except Exception as exc:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Could not read that image file",
        ) from exc
