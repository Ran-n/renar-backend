#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:25:42.200759
Revised: 2026/11/25 10:50:20.238182

DB-side helpers for the content-addressed image store.

Six columns reference images rows: users.avatar_id, users.background_id,
media_items.custom_poster_image_id, media_items.custom_backdrop_image_id,
episode_custom_stills.still_image_id and external_images.image_id.
Everything that attaches or garbage-collects an image must go through here
so the reference counting stays in one place — a GC that only checked
avatars would delete a file still used as somebody's custom poster or as a
cached external image.
"""

import logging

from sqlalchemy import event, func, or_, select, text
from sqlalchemy.exc import IntegrityError, SQLAlchemyError
from sqlalchemy.orm import Session, SessionTransaction

from ..database import SessionLocal
from ..models import EpisodeCustomStill, ExternalImage, Image, LibraryEntry, User
from .storage import delete_image, hash_bytes, store_image

_log = logging.getLogger(__name__)

# Session.info key: ids of images that lost a reference in this session.
_CANDIDATES = "images_to_collect"


def _lock_key(hash_: str) -> int:
    """The advisory lock of one image, as the signed 64-bit key Postgres takes.
    Whoever attaches the image holds it shared until their commit; whoever
    deletes it holds it alone, so neither can miss the other."""
    return int.from_bytes(bytes.fromhex(hash_[:16]), signed=True)


def image_row_for(raw: bytes, db: Session, source_url: str | None = None) -> Image:
    """Find-or-create the (deduplicated) image row for these bytes; the file
    is written to the store when missing. Race-safe: concurrent requests
    for the same bytes converge on one row, and the image isn't collected
    before this transaction ends, so attach it in the same one.

    `source_url` (the TMDB alternate URL this was downloaded from, when
    applicable) is recorded whenever the resolved row doesn't have one yet —
    including a dedup hit against a row created before this column existed,
    or an upload-only row later matched by a TMDB pick with the same bytes.
    A row that already has a (possibly different) source_url is left alone:
    first-recorded wins rather than flip-flopping on every dedup hit. It's a
    best-effort hint for the frontend's "this is your current pick"
    highlight in the alternates picker, not a guarantee."""
    db.execute(select(func.pg_advisory_xact_lock_shared(_lock_key(hash_bytes(raw)))))
    hash_ = store_image(raw)  # no-op when the identical file already exists
    image = db.query(Image).filter_by(hash=hash_).first()
    if image is not None:
        if source_url is not None and image.source_url is None:
            image.source_url = source_url
            db.flush()
        return image
    try:
        with db.begin_nested():
            image = Image(hash=hash_, size_bytes=len(raw), source_url=source_url)
            db.add(image)
        db.flush()
        return image
    except IntegrityError:
        image = db.query(Image).filter_by(hash=hash_).first()
        if image is None:
            raise
        if source_url is not None and image.source_url is None:
            image.source_url = source_url
            db.flush()
        return image


def gc_image(image_id: int | None, db: Session) -> None:
    """Have an image that lost a reference collected (its row and its file)
    once `db`'s transaction is over, if nothing references it by then."""
    if image_id is not None:
        db.info.setdefault(_CANDIDATES, set()).add(image_id)


@event.listens_for(Session, "after_transaction_end")
def _collect_candidates(session: Session, transaction: SessionTransaction) -> None:
    """Runs once the session has given its connection back. After a rollback
    the references are there again, and _collect finds them."""
    if transaction.parent is not None:  # a savepoint: nothing is final yet
        return
    for image_id in sorted(session.info.pop(_CANDIDATES, ())):
        try:
            _collect(image_id)
        except SQLAlchemyError:
            # the caller's own change is committed: an image left over must
            # not turn it into an error
            _log.exception("image id=%s was not collected and stays stored", image_id)


def _collect(image_id: int) -> None:
    """Delete an image nobody references. It has a transaction of its own and
    waits for a single lock, so it can't deadlock with the request it follows
    or with another collection."""
    with SessionLocal() as db:
        hash_ = db.query(Image.hash).filter_by(id=image_id).scalar()
        if hash_ is None:
            return
        db.execute(text("SET LOCAL lock_timeout = '5s'"))
        db.execute(select(func.pg_advisory_xact_lock(_lock_key(hash_))))
        # read again: it may have been attached or collected meanwhile
        image = db.get(Image, image_id)
        if image is None or _is_referenced(image_id, db):
            return
        _log.debug("collecting image id=%s hash=%s", image_id, hash_[:12])
        db.delete(image)
        db.flush()
        delete_image(hash_)  # before the commit, which releases the lock
        db.commit()


def _is_referenced(image_id: int, db: Session) -> bool:
    # Four LIMIT-1 checks (short-circuiting) instead of six COUNT queries —
    # each uses LIMIT 1 and Python's `or` stops as soon as a reference is found.
    # Same-table checks are combined with OR so they hit each table at most once.
    return (
        db.query(User).filter(or_(User.avatar_id == image_id, User.background_id == image_id)).first() is not None
        or db.query(LibraryEntry)
        .filter(
            or_(
                LibraryEntry.custom_poster_image_id == image_id,
                LibraryEntry.custom_backdrop_image_id == image_id,
            )
        )
        .first()
        is not None
        or db.query(EpisodeCustomStill).filter(EpisodeCustomStill.still_image_id == image_id).first() is not None
        or db.query(ExternalImage).filter(ExternalImage.image_id == image_id).first() is not None
    )
