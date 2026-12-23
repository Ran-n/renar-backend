#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:41.806012
Revised: 2026/12/23 14:19:50.104436

The pictures part of a Renar-export import: the avatar and profile background,
and each library entry's own poster, backdrop and episode stills. The archive
carries the uploaded ones (images/<hash>.jpg); one picked from the catalog is
named by its address and downloaded again, only when the picker could offer it.

Every picture goes through the same decoding, size limit and image store as an
upload, and the same premium rules. A place that already holds a picture keeps
it, so a second import adds nothing. What can't be restored is counted.
"""

import logging
import re
from collections import Counter
from collections.abc import Iterable
from concurrent.futures import Executor, ThreadPoolExecutor
from dataclasses import dataclass
from enum import StrEnum
from itertools import batched

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..image_urls import artwork_id_of_source
from ..media.image_service import image_row_for
from ..media.image_utils import AVATAR_MAX, BACKDROP_MAX, BACKGROUND_MAX, POSTER_MAX, normalize_jpeg
from ..models import EpisodeCustomStill, LibraryEntry, MediaType, User
from ..routers._picture_sources import artwork_source_url, download_artwork
from . import archive_reader
from .import_limits import ImportRefusedError, episode_number, log_dropped, season_number
from .import_readers import json_objects
from .premium import premium_active
from .renar_import_run import ImportRun

_log = logging.getLogger(__name__)

# The pictures one import restores; past it they are left out and counted.
MAX_IMPORT_PICTURES = 5000
# Read from the archive at once: at the sizes the store keeps, well inside MAX_READ_BYTES.
_ARCHIVE_BATCH = 40
_DOWNLOAD_BATCH = 16
_DOWNLOADS_AT_ONCE = 4

_ARCHIVED = re.compile(r"images/[0-9a-f]{64}\.jpg", re.ASCII)


class PictureKind(StrEnum):
    avatar = "avatar"
    background = "background"
    poster = "poster"
    backdrop = "backdrop"
    still = "still"


@dataclass(frozen=True)
class _Rule:
    """The most a kind of picture is kept at, the catalog size it is downloaded
    in, and the column that holds it (a still has a row of its own instead)."""

    max_size: tuple[int, int]
    catalog_size: str
    column: str = ""


_RULES = {
    PictureKind.avatar: _Rule(AVATAR_MAX, "w500", "avatar_id"),
    PictureKind.background: _Rule(BACKGROUND_MAX, "w1280", "background_id"),
    PictureKind.poster: _Rule(POSTER_MAX, "w500", "custom_poster_image_id"),
    PictureKind.backdrop: _Rule(BACKDROP_MAX, "w780", "custom_backdrop_image_id"),
    PictureKind.still: _Rule(BACKDROP_MAX, "original"),
}


@dataclass(frozen=True)
class PictureSlot:
    """A place for a picture (the account's, an entry's or an episode's), and how
    the export names the picture that goes there."""

    kind: PictureKind
    ref: object
    item_id: int | None = None
    season: int | None = None
    episode: int | None = None


def profile_pictures(profile: dict) -> list[PictureSlot]:
    """The avatar and background a profile names."""
    kinds = (PictureKind.avatar, PictureKind.background)
    return [PictureSlot(kind, profile[kind.value]) for kind in kinds if profile.get(kind.value)]


def entry_pictures(row: dict, item_id: int, media_type: MediaType) -> list[PictureSlot]:
    """The pictures a library row names, for the entry it went into. A still of
    something that isn't an episode is left out."""
    kinds = (PictureKind.poster, PictureKind.backdrop)
    slots = [PictureSlot(kind, row[kind.value], item_id) for kind in kinds if row.get(kind.value)]
    if media_type != MediaType.tv_show:
        return slots
    for still in json_objects(row.get("episode_stills")):
        season, episode = season_number(still.get("season")), episode_number(still.get("episode"))
        if season is not None and episode is not None and still.get("image"):
            slots.append(PictureSlot(PictureKind.still, still["image"], item_id, season, episode))
    return slots


def _download(source: tuple[str, str]) -> bytes | int:
    """A catalog picture's bytes, or the status that says why there are none."""
    try:
        return download_artwork(*source)
    except HTTPException as exc:
        return exc.status_code


def _sized(raw: bytes, max_size: tuple[int, int]) -> bytes | None:
    """The file as an upload would be stored; None for one an upload would refuse."""
    try:
        return normalize_jpeg(raw, max_size)
    except HTTPException:  # its 422: not a picture, or too large a one
        return None


class _PictureImport:
    def __init__(self, db: Session, run: ImportRun, archive: bytes) -> None:
        self.db = db
        self.run = run
        self.archive = archive
        self.dropped: Counter[str] = Counter()
        self.done = 0
        self.archive_refused = False
        self.catalog_down = False

    def _tick(self, count: int = 1) -> None:
        self.done += count
        self.run.report(done=self.done)

    def _skip(self, reason: str, slots: Iterable[PictureSlot]) -> None:
        count = len(list(slots))
        if count:
            self.dropped[reason] += count
            self.run.summary["pictures_skipped"] += count
            self._tick(count)

    def restore(self, slots: list[PictureSlot]) -> None:
        self._skip("pictures past the most one import restores", slots[MAX_IMPORT_PICTURES:])
        archived: dict[str, list[PictureSlot]] = {}
        picked: dict[tuple[str, str], list[PictureSlot]] = {}
        for slot in self._empty(self._allowed(slots[:MAX_IMPORT_PICTURES])):
            ref = slot.ref if isinstance(slot.ref, str) else ""
            if _ARCHIVED.fullmatch(ref):
                archived.setdefault(ref, []).append(slot)
            elif artwork_id := artwork_id_of_source(ref):
                picked.setdefault((artwork_id, _RULES[slot.kind].catalog_size), []).append(slot)
            else:
                self._skip("pictures named by neither a file of the archive nor a catalog address", [slot])
        self.db.commit()  # nothing is held while files are read and downloaded
        self._from_archive(archived)
        self._from_catalog(picked)

    def _allowed(self, slots: list[PictureSlot]) -> list[PictureSlot]:
        """The slots the account may fill today, as the routes that set them would decide."""
        user = self.db.get(User, self.run.user_id, populate_existing=True)
        if user is None:
            raise ImportRefusedError("This account no longer exists.")
        allowed = dict.fromkeys(PictureKind, user.is_premium) | {
            PictureKind.avatar: True,
            PictureKind.background: premium_active(user, "background"),
        }
        self._skip("pictures that need premium", [slot for slot in slots if not allowed[slot.kind]])
        return [slot for slot in slots if allowed[slot.kind]]

    def _empty(self, slots: list[PictureSlot]) -> list[PictureSlot]:
        """The slots without a picture yet; the others keep theirs, uncounted."""
        empty = []
        for slot in slots:
            holder = self._holder(slot, lock=False)
            if holder is None or not self._filled(slot, holder):
                empty.append(slot)
            else:
                self._tick()
        return empty

    def _holder(self, slot: PictureSlot, *, lock: bool) -> User | LibraryEntry | None:
        """The row the picture belongs to; None when it was deleted during the import."""
        model, row_id = (User, self.run.user_id) if slot.item_id is None else (LibraryEntry, slot.item_id)
        return self.db.get(model, row_id, with_for_update=True if lock else None)

    def _filled(self, slot: PictureSlot, holder: User | LibraryEntry) -> bool:
        if slot.kind != PictureKind.still:
            return getattr(holder, _RULES[slot.kind].column) is not None
        place = {"media_item_id": slot.item_id, "season": slot.season, "episode": slot.episode}
        return self.db.query(EpisodeCustomStill.id).filter_by(**place).first() is not None

    def _from_archive(self, wanted: dict[str, list[PictureSlot]]) -> None:
        for names in batched(sorted(wanted), _ARCHIVE_BATCH, strict=False):
            files = self._read_files(names)
            for name in names:
                self._place(wanted[name], files.get(name), missing="pictures that can't be read from the archive")

    def _read_files(self, names: tuple[str, ...]) -> dict[str, bytes]:
        """Those of ``names`` the archive holds. After one refusal nothing more is
        read: the rest would be refused the same way, each time at full cost."""
        if self.archive_refused:
            return {}
        try:
            return archive_reader.read(self.archive, names)
        except ImportRefusedError as exc:
            _log.warning("import for user_id=%s: the archive's pictures can't be read: %s", self.run.user_id, exc)
            self.archive_refused = True
            return {}

    def _from_catalog(self, wanted: dict[tuple[str, str], list[PictureSlot]]) -> None:
        with ThreadPoolExecutor(_DOWNLOADS_AT_ONCE, thread_name_prefix="import-pictures") as pool:
            for sources in batched(wanted, _DOWNLOAD_BATCH, strict=False):
                for source, raw in self._downloads(pool, sources).items():
                    address = artwork_source_url(*source)
                    self._place(wanted[source], raw, missing="pictures the catalog didn't give", source_url=address)

    def _downloads(self, pool: Executor, sources: tuple[tuple[str, str], ...]) -> dict[tuple[str, str], bytes | None]:
        """Each source's bytes, None without them. Once the catalog is down, nothing more is asked of it."""
        if self.catalog_down:
            return dict.fromkeys(sources)
        answers = list(pool.map(_download, sources))
        self.catalog_down = status.HTTP_502_BAD_GATEWAY in answers
        return {s: a if isinstance(a, bytes) else None for s, a in zip(sources, answers, strict=True)}

    def _place(
        self, slots: list[PictureSlot], raw: bytes | None, *, missing: str, source_url: str | None = None
    ) -> None:
        """Put one file in every slot that names it; without the file, count them as ``missing``."""
        if raw is None:
            self._skip(missing, slots)
            return
        by_size: dict[tuple[int, int], bytes | None] = {}  # decoded once, however many slots name it
        for slot in slots:
            size = _RULES[slot.kind].max_size
            if size not in by_size:
                by_size[size] = _sized(raw, size)
            if by_size[size] is None:
                self._skip("pictures that can't be read or are too large", [slot])
            else:
                self._attach(slot, by_size[size], source_url)

    def _attach(self, slot: PictureSlot, jpeg: bytes, source_url: str | None) -> None:
        """Put the picture in its place unless the user filled it meanwhile. Commits."""
        holder = self._holder(slot, lock=True)
        if holder is None:
            self.db.rollback()
            self._skip("pictures of a title removed during the import", [slot])
            return
        if not self._filled(slot, holder):
            image_id = image_row_for(jpeg, self.db, source_url=source_url).id
            if slot.kind == PictureKind.still:
                place = {"media_item_id": slot.item_id, "season": slot.season, "episode": slot.episode}
                self.db.add(EpisodeCustomStill(**place, still_image_id=image_id))
            else:
                setattr(holder, _RULES[slot.kind].column, image_id)
            self.run.summary["pictures"] += 1
        self.db.commit()
        self._tick()


def import_pictures(db: Session, run: ImportRun, slots: list[PictureSlot], *, archive: bytes) -> None:
    """Restore the pictures ``slots`` name, from ``archive`` or the catalog."""
    run.report(stage="Restoring pictures", done=0, total=len(slots))
    job = _PictureImport(db, run, archive)
    job.restore(slots)
    log_dropped(run.user_id, "pictures", job.dropped)
