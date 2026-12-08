#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:16.395889
Revised: 2026/12/08 22:21:53.436025

Content-addressed file store.

Layout (git-style two-level fan-out, so no directory grows unbounded):

    media/
      images/
        3f/
          a2/
            3fa29c...e1.jpg

A file's name is the blake3 hash of its bytes; identical content is stored
exactly once and shared by every row that references it.
"""

import logging
import os
import uuid
from pathlib import Path

import blake3

from ..config import settings

IMAGES_ROOT = Path(settings.media_dir) / "images"

_log = logging.getLogger(__name__)


def hash_bytes(data: bytes) -> str:
    return blake3.blake3(data).hexdigest()


def image_path(hash_: str) -> Path:
    return IMAGES_ROOT / hash_[:2] / hash_[2:4] / f"{hash_}.jpg"


def store_image(data: bytes) -> str:
    """Write bytes to the store (no-op if already present); returns the hash.

    A file of the wrong size is a write that was cut short, and is replaced."""
    hash_ = hash_bytes(data)
    path = image_path(hash_)
    if not (path.is_file() and path.stat().st_size == len(data)):
        _write_atomic(path, data)
    return hash_


def _write_atomic(path: Path, data: bytes) -> None:
    """Write beside `path`, then rename over it: a reader or a crash never
    sees half an image, which would be served (and cached by clients) as is."""
    try:
        _write_beside(path, data)
    except FileNotFoundError:
        # delete_image prunes a shard directory once it is empty: this one
        # vanished between our mkdir and the write. Make it again and write once more.
        _log.debug("shard directory of image %s was pruned mid-write; writing again", path.stem)
        _write_beside(path, data)
    except PermissionError:
        # Windows refuses to rename over a file being read: a concurrent
        # request already stored these same bytes
        if not (path.is_file() and path.stat().st_size == len(data)):
            raise
        _log.debug("image %s was stored by a concurrent request", path.stem)


def _write_beside(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(f".{path.stem}-{uuid.uuid4().hex}.part")
    try:
        part.write_bytes(data)
        os.replace(part, path)
    finally:
        part.unlink(missing_ok=True)


def delete_image(hash_: str) -> None:
    """Remove a file from the store; prunes now-empty shard directories."""
    path = image_path(hash_)
    try:
        path.unlink()
    except FileNotFoundError:
        return  # already gone — nothing to prune either
    except OSError:
        _log.error("could not delete image file %s; it is left behind", path, exc_info=True)
        return
    for parent in (path.parent, path.parent.parent):
        try:
            parent.rmdir()  # only succeeds when empty — exactly what we want
        except OSError:
            break
