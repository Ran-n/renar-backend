#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/24 12:36:40.138297
Revised: 2026/12/14 22:43:31.549641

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

from ..database import constraint_failure, get_db, is_unique_violation
from ..models import Review, ReviewLike, ReviewReport, ReviewWhitelist, User
from ..schemas import ReportCreate, ReviewCreate, ReviewOut, ReviewUpdate
from ..social.blocks import hidden_filter, is_hidden
from ..social.errors import TargetGone
from ..social.reactions import DISLIKE, LIKE, ReactionTarget, clear_reaction, reaction_counts, set_reaction
from ..social.reports import ReportTarget, add_report, remove_report
from ..users.auth import get_current_user
from ..users.premium import flair
from .title_query import TitleQuery, find_named_title, find_or_create_named_title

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


def _with_relations(query):
    """The review query with what _review_out reads, loaded for the whole list at once:
    the author, the likes and each liker (for the banned check), and the reports. One
    query each, not one per review or per like."""
    return query.options(
        selectinload(Review.author),
        selectinload(Review.likes).selectinload(ReviewLike.user),
        selectinload(Review.reports),
    )


def _loaded_review(db: Session, review_id: int) -> Review:
    """One review with what _review_out reads, re-read after a write expired it.
    404 when it was deleted right after that write's commit."""
    review = _with_relations(db.query(Review)).filter(Review.id == review_id).one_or_none()
    if review is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return review


@router.get("/reviews", response_model=list[ReviewOut])
def list_reviews(
    where: TitleQuery = Depends(),
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    target = find_named_title(db, where)
    if target is None:  # nobody has tracked or reviewed this title yet
        return []
    query = _with_relations(db.query(Review)).filter(Review.title_id == target.id)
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
    target = find_or_create_named_title(db, where)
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
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, "uq_review_user_title"):
            _log.error("writing a review failed on a constraint that is not a duplicate: %s", constraint_failure(exc))
            raise
        # Two simultaneous submissions from the same reviewer raced past the
        # SELECT check above — surface the same 409 as the pre-commit path.
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already reviewed this title — edit your existing review instead",
        ) from None
    # the duplicate was checked above; one re-read loads the saved review with the relations _review_out reads
    return _review_out(_loaded_review(db, review.id), me, {review.user_id})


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
    review = _loaded_review(db, review_id)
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
    target = ReactionTarget(ReviewLike, ReviewLike.review_id, review_id, "uq_review_like")
    try:
        set_reaction(db, target, me.id, value=value)
    except TargetGone:  # the review was deleted between the check above and the write
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None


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
    clear_reaction(db, ReactionTarget(ReviewLike, ReviewLike.review_id, review_id, "uq_review_like"), me.id, value=LIKE)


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
    clear_reaction(
        db, ReactionTarget(ReviewLike, ReviewLike.review_id, review_id, "uq_review_like"), me.id, value=DISLIKE
    )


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
    target = ReportTarget(ReviewReport, ReviewReport.review_id, review_id, ReviewReport.reporter_id, "uq_review_report")
    try:
        add_report(db, target, me.id, reason=reason)
    except TargetGone:  # the review was deleted between the check above and the write
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None


@router.delete("/reviews/{review_id}/report", status_code=status.HTTP_204_NO_CONTENT)
def unreport_review(
    review_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    remove_report(
        db,
        ReportTarget(ReviewReport, ReviewReport.review_id, review_id, ReviewReport.reporter_id, "uq_review_report"),
        me.id,
    )
