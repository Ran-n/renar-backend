#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:40:41.107343
Revised: 2026/12/25 19:50:21.087466

Whether the image store has room for one more catalog picture. Those pictures
are fetched for anybody who asks and never deleted, so what they may take is
bounded: past MAX_CATALOG_BYTES in all, or with less than MIN_FREE_BYTES left
on the disk, a picture is still shown but no longer kept
(routers/catalog_images.py). Uploads are not counted here: they need an account.

The total is read from the database at most once a minute; what is stored in
between is added in memory (single worker, like fetch_budget.py).
"""

import logging
import shutil
import threading
import time

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from ..models import ExternalImage, Image
from . import storage

_log = logging.getLogger(__name__)

MAX_CATALOG_BYTES = 5_000_000_000
MIN_FREE_BYTES = 3_000_000_000  # for the database, its dumps, the logs and an update
_RECOUNT_SECONDS = 60.0


def _stored_bytes(db: Session) -> int:
    kept = select(ExternalImage.image_id)
    return db.scalar(select(func.coalesce(func.sum(Image.size_bytes), 0)).where(Image.id.in_(kept)))


def _free_bytes() -> int:
    storage.IMAGES_ROOT.mkdir(parents=True, exist_ok=True)
    return shutil.disk_usage(storage.IMAGES_ROOT).free


class StoreRoom:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.clear()

    def clear(self) -> None:
        self._used = self._free = 0
        self._counted_at: float | None = None

    def take(self, db: Session, size: int) -> bool:
        """Count ``size`` bytes about to be stored; False when there is no room."""
        with self._lock:
            now = time.monotonic()
            if self._counted_at is None or now - self._counted_at >= _RECOUNT_SECONDS:
                self._used, self._free, self._counted_at = _stored_bytes(db), _free_bytes(), now
                if not self._fits(0):
                    _log.warning("catalog pictures are not kept: %d bytes stored, %d free", self._used, self._free)
            if not self._fits(size):
                return False
            self._used += size
            self._free -= size
            return True

    def _fits(self, size: int) -> bool:
        return self._used + size <= MAX_CATALOG_BYTES and self._free - size >= MIN_FREE_BYTES
