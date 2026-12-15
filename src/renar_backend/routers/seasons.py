#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/14 00:22:43.610711
Revised: 2026/12/15 02:37:12.601850

Season ratings: the caller's own 1-100 grade for one whole season of a show
in their library, separate from the show's overall rating and from each
episode's rating.

A season can be rated only once every aired episode of it is watched (see
catalog/progress.py's season_is_complete): the same "only after actually
watching it" rule the title-level rating implies. The grade is never
derived from or pre-filled with any episode's rating. It is one editable
fact per (library entry, season): rewatching a season does not add another.
"""

import logging
from dataclasses import dataclass

from fastapi import APIRouter, Depends, HTTPException, Path, status
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..catalog.progress import season_is_complete
from ..database import constraint_failure, get_db, is_unique_violation
from ..events import publish as publish_event
from ..models import LibraryEntry, MediaType, SeasonRating, User
from ..schemas import PG_INT32_MAX, SeasonRatingOut, SeasonRatingSet
from ..tmdb.tmdb_episodes import ensure_seasons_synced
from ..users.auth import get_current_user
from .media import _get_owned_item, _lock_entry

router = APIRouter(prefix="/media", tags=["seasons"])
_log = logging.getLogger(__name__)

_SEASON = Path(ge=0, le=PG_INT32_MAX)


def _get_rating(db: Session, item_id: int, season: int) -> SeasonRating | None:
    return db.query(SeasonRating).filter(SeasonRating.media_item_id == item_id, SeasonRating.season == season).first()


def _save_season_rating(db: Session, item: LibraryEntry, season: int, *, rating: int) -> SeasonRating:
    """Insert or update the season's grade and commit. A concurrent request that
    inserted the same season first is the only duplicate accepted: this grade is
    then applied to that row. Any other constraint failure is logged and re-raised."""
    row = _get_rating(db, item.id, season)
    if row is None:
        row = SeasonRating(media_item_id=item.id, season=season, rating=rating)
        db.add(row)
    else:
        row.rating = rating
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, "uq_item_season_rating"):
            _log.error(
                "saving a season rating failed on a constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        _log.info("concurrent season rating for item %s season %s: updating the existing row", item.id, season)
        row = _get_rating(db, item.id, season)
        if row is None:  # and it was deleted again in between: nothing to update
            raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Try again") from None
        row.rating = rating
        db.commit()
    return row


@dataclass(frozen=True)
class _SeasonTarget:
    """The path of a season rating: the library item and the season number."""

    item_id: int
    season: int = _SEASON


@router.put("/{item_id}/seasons/{season}/rating", response_model=SeasonRatingOut)
def set_season_rating(
    data: SeasonRatingSet,
    target: _SeasonTarget = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Rate (or re-rate) a season the caller has fully watched."""
    item_id, season = target.item_id, target.season
    item = _get_owned_item(item_id, user, db)
    if item.media_type != MediaType.tv_show:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Only a TV show has seasons")
    ensure_seasons_synced(db, item.title_ref, {season})
    _lock_entry(item, db)  # after the sync, which commits: the check and the save see the entry as it is now
    if not season_is_complete(db, item, season):
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="Watch every aired episode of this season before rating it",
        )
    row = _save_season_rating(db, item, season, rating=data.rating)
    publish_event(user.id, "library_changed")
    return {"season": season, "rating": row.rating}


@router.delete("/{item_id}/seasons/{season}/rating", status_code=status.HTTP_204_NO_CONTENT)
def clear_season_rating(
    item_id: int,
    season: int = _SEASON,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Remove the caller's rating for a season; a no-op when there is none.
    Allowed whether or not the season is still fully watched."""
    item = _get_owned_item(item_id, user, db)
    row = _get_rating(db, item.id, season)
    if row is None:
        return
    db.delete(row)
    db.commit()
    publish_event(user.id, "library_changed")
