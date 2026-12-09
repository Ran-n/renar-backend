#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/24 12:36:40.138297
Revised: 2026/12/09 00:20:14.335767

Reviews: longer, considered write-ups on a title, distinct from the casual
Comments thread — restricted to a hand-picked whitelist of reviewers (see
models.py's Review/ReviewWhitelist docstrings). Reads are open to any
authenticated user; only whitelisted users may write.
"""

import logging
from collections.abc import Iterable

from fastapi import APIRouter, Depends, HTTPException, status
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, selectinload

from ..catalog.titles import TitleSpec, find_or_create_title, find_title
from ..database import get_db
from ..models import Review, ReviewLike, ReviewReport, ReviewWhitelist, User
from ..schemas import ReportCreate, ReviewCreate, ReviewOut, ReviewUpdate
from ..social.blocks import hidden_filter, is_hidden
from ..social.reactions import DISLIKE, LIKE, ReactionTarget, clear_reaction, reaction_counts, set_reaction
from ..social.reports import ReportTarget, add_report, remove_report
from ..users.auth import get_current_user
from ..users.premium import flair
from .title_query import TitleQuery

router = APIRouter(prefix="/media", tags=["reviews"])
_log = logging.getLogger(__name__)


def is_whitelisted_reviewer(user_id: int, db: Session) -> bool:
    return db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).first() is not None


def reviewer_ids(db: Session, user_ids: Iterable[int]) -> set[int]:
    """Batched whitelist-membership check for a set of users — one query
    regardless of list size, for callers rendering many authors at once
    (comment threads, review lists, profile batches) so the reviewer badge
    doesn't cost a query per author (see comments.py/social.py callers)."""
    ids = set(user_ids)
    if not ids:
        return set()
    rows = db.query(ReviewWhitelist.user_id).filter(ReviewWhitelist.user_id.in_(ids)).all()
    return {r[0] for r in rows}


def _require_target(tmdb_id: int | None, title: str | None) -> None:
    if tmdb_id is None and not title:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Provide tmdb_id or title",
        )


def _review_out(review: Review, me: User, reviewer_user_ids: set[int]) -> dict:
    return {
        "id": review.id,
        "title_id": review.title_id,
        "user_id": review.user_id,
        "username": review.author.username,
        "avatar": review.author.avatar,
        **flair(review.author, reviewer_user_ids),
        "text": review.text,
        "rating": review.rating,
        "created_at": review.created_at,
        "updated_at": review.updated_at,
        "mine": review.user_id == me.id,
        **reaction_counts(review.likes, me.id),
        "reported_by_me": any(r.reporter_id == me.id for r in review.reports),
    }


def _resolve_target(db: Session, where: TitleQuery):
    _require_target(where.tmdb_id, where.title)
    if where.tmdb_id is not None and not where.title:
        target = find_title(db, TitleSpec(where.media_type, tmdb_id=where.tmdb_id))
        if target is None:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Provide title for a tmdb_id not seen before",
            )
        return target
    return find_or_create_title(db, TitleSpec(where.media_type, tmdb_id=where.tmdb_id, title=where.title))


@router.get("/reviews", response_model=list[ReviewOut])
def list_reviews(
    where: TitleQuery = Depends(),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _require_target(where.tmdb_id, where.title)
    target = find_title(db, TitleSpec(where.media_type, tmdb_id=where.tmdb_id, title=where.title))
    if target is None:  # nobody has tracked or reviewed this title yet
        return []
    query = (
        db.query(Review)
        # likes and reports too: one extra query each for the whole list,
        # not one per review
        .options(
            selectinload(Review.author),
            selectinload(Review.likes).selectinload(ReviewLike.user),
            selectinload(Review.reports),
        )
        .filter(Review.title_id == target.id)
    )
    query = query.filter(hidden_filter(db, me.id, Review.user_id))
    # Not paged on purpose: one review per user and title (uq_review_user_title),
    # and only admin-whitelisted reviewers write them, so a title has at most as
    # many reviews as there are reviewers.
    reviews = query.order_by(Review.created_at.desc()).all()
    rev_ids = reviewer_ids(db, {r.user_id for r in reviews})
    return [_review_out(r, me, rev_ids) for r in reviews]


@router.post("/reviews", status_code=status.HTTP_201_CREATED, response_model=ReviewOut)
def create_review(
    data: ReviewCreate,
    where: TitleQuery = Depends(),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    if not is_whitelisted_reviewer(me.id, db):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Not on the reviewer whitelist")
    target = _resolve_target(db, where)
    existing = db.query(Review).filter(Review.user_id == me.id, Review.title_id == target.id).first()
    if existing is not None:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already reviewed this title — edit your existing review instead",
        )
    review = Review(user_id=me.id, title_id=target.id, text=data.text, rating=data.rating)
    db.add(review)
    try:
        db.commit()
    except IntegrityError:
        db.rollback()
        # Two simultaneous submissions from the same reviewer raced past the
        # SELECT check above — surface the same 409 as the pre-commit path.
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already reviewed this title — edit your existing review instead",
        ) from None
    db.refresh(review)
    # already checked above — no second query needed for this single-user case
    return _review_out(review, me, {review.user_id})


@router.patch("/reviews/{review_id}", response_model=ReviewOut)
def update_review(
    review_id: int,
    data: ReviewUpdate,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    review = db.get(Review, review_id)
    if review is None or review.user_id != me.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    # Editing is writing: a reviewer taken off the whitelist keeps the right
    # to delete their review, not to rewrite it.
    if not is_whitelisted_reviewer(me.id, db):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Not on the reviewer whitelist")
    review.text = data.text
    review.rating = data.rating
    db.commit()
    db.refresh(review)
    return _review_out(review, me, {review.user_id})


@router.delete("/reviews/{review_id}", status_code=status.HTTP_204_NO_CONTENT)
def delete_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    review = db.get(Review, review_id)
    if review is None or review.user_id != me.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    db.delete(review)
    db.commit()


def _set_reaction(db: Session, review_id: int, me: User, *, value: int) -> None:
    """Set the caller's reaction (see social/reactions.py) on a review that
    must exist. Any signed-in user may react, own reviews included, same as
    comments: reading is open to everyone, so reacting is too. A review
    hidden by a block answers like a missing one."""
    review = db.get(Review, review_id)
    if review is None or is_hidden(db, me.id, review.user_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    set_reaction(db, ReactionTarget(ReviewLike, ReviewLike.review_id, review_id), me.id, value=value)


@router.post("/reviews/{review_id}/like", status_code=status.HTTP_204_NO_CONTENT)
def like_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _set_reaction(db, review_id, me, value=LIKE)


@router.delete("/reviews/{review_id}/like", status_code=status.HTTP_204_NO_CONTENT)
def unlike_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    clear_reaction(db, ReactionTarget(ReviewLike, ReviewLike.review_id, review_id), me.id, value=LIKE)


@router.post("/reviews/{review_id}/dislike", status_code=status.HTTP_204_NO_CONTENT)
def dislike_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    _set_reaction(db, review_id, me, value=DISLIKE)


@router.delete("/reviews/{review_id}/dislike", status_code=status.HTTP_204_NO_CONTENT)
def undislike_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    clear_reaction(db, ReactionTarget(ReviewLike, ReviewLike.review_id, review_id), me.id, value=DISLIKE)


@router.post("/reviews/{review_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def report_review(
    review_id: int,
    data: ReportCreate | None = None,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    review = db.get(Review, review_id)
    # A review hidden by a block answers like a missing one, as for reactions.
    if review is None or is_hidden(db, me.id, review.user_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    if review.user_id == me.id:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="You can't report your own review")
    reason = data.reason if data else ""
    add_report(
        db,
        ReportTarget(ReviewReport, ReviewReport.review_id, review_id, ReviewReport.reporter_id),
        me.id,
        reason=reason,
    )


@router.delete("/reviews/{review_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def unreport_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    remove_report(db, ReportTarget(ReviewReport, ReviewReport.review_id, review_id, ReviewReport.reporter_id), me.id)
