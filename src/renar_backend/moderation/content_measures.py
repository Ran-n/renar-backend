#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.565215
Revised: 2026/12/23 12:39:47.664133

Decisions on reported content: remove a comment or a review, or dismiss the
reports on a comment, a review or a profile (no rule broken, and each
reporter is told so: DSA art. 16(5)). The admin panel (routers/admin/
moderation.py, reports.py) and the server's commands (report_cli.py) both
call these, so the two can't drift.

Each runs in one moderation transaction (decisions.moderation_transaction):
the target row is locked first, so a report filed meanwhile waits and then
finds the target gone (its insert fails, answered 404), and a report is never
cleared unanswered. Removing a comment also removes its whole reply subtree;
each reply removed by it gets its own decision (reason ``parent_removed``),
its author is told and its reporters too. A refusal is an ActionRefused.
The caller logs what was done, naming who did it.
"""

from sqlalchemy.orm import Session

from ..models import (
    Comment,
    CommentReport,
    ModerationAction,
    ModerationReason,
    Review,
    ReviewReport,
    User,
    UserReport,
)
from ..refusal import ActionRefused
from ..social.comment_placeholders import prune_placeholders
from .decisions import (
    Measure,
    Recipient,
    comment_reporters,
    lock_row,
    moderation_transaction,
    profile_reporters,
    review_reporters,
)
from .reasons import Ruling, parse_reason


def _reply_tree(db: Session, root_id: int) -> list[Comment]:
    """Every reply under the comment, at every depth, each locked."""
    replies: list[Comment] = []
    level = [root_id]
    while level:
        found = db.query(Comment).populate_existing().with_for_update().filter(Comment.parent_id.in_(level)).all()
        replies += found
        level = [reply.id for reply in found]
    return replies


def _comment_measure(db: Session, comment: Comment, action: ModerationAction, *, ruling: Ruling) -> Measure:
    return Measure(
        action=action,
        reason=parse_reason(action, ruling.reason),
        moderator=ruling.moderator,
        user=comment.author,
        details=ruling.details,
        target_id=comment.id,
        content=comment.text,
        reporters=comment_reporters(db, comment.id),
    )


def _removed_reply_measure(db: Session, reply: Comment, ruling: Ruling) -> Measure:
    """A reply removed because the comment it answers was: the author is told,
    the reason is the server's, not a breach by the reply."""
    return Measure(
        action=ModerationAction.comment_removed,
        reason=ModerationReason.parent_removed,
        moderator=ruling.moderator,
        user=reply.author,
        target_id=reply.id,
        content=reply.text,
        reporters=comment_reporters(db, reply.id),
    )


def delete_comment(db: Session, comment: Comment, ruling: Ruling, *, background_tasks) -> int:
    """Remove the comment with its likes, reports and whole reply subtree; each
    reply gets its own decision and its author and reporters are told. Returns
    the comment's author's id. Refused (404) when it's already gone."""
    target = lock_row(db, Comment, comment.id)
    if target is None or target.user_id is None:  # a deleted account's placeholder has nothing to remove
        raise ActionRefused(404, "Comment not found")
    measure = _comment_measure(db, target, ModerationAction.comment_removed, ruling=ruling)
    author_id = measure.user.id
    parent_id = target.parent_id
    replies = _reply_tree(db, target.id)
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        for reply in replies:
            if reply.user_id is not None:  # a placeholder has no author to tell
                ledger.record(_removed_reply_measure(db, reply, ruling))
        db.delete(target)  # ORM delete cascades the likes, reports and reply subtree
        db.flush()
        prune_placeholders(db, [parent_id])
    return author_id


def dismiss_comment_reports(db: Session, comment: Comment, ruling: Ruling, *, background_tasks) -> int:
    """Keep the comment and clear its reports; returns how many reporters
    were told. Refused (404) when it's gone or has none."""
    target = lock_row(db, Comment, comment.id)
    if target is None or not comment_reporters(db, target.id):
        raise ActionRefused(404, "This comment has no reports")
    measure = _comment_measure(db, target, ModerationAction.comment_report_dismissed, ruling=ruling)
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        db.query(CommentReport).filter(
            CommentReport.comment_id == target.id, CommentReport.user_id.in_(_told_ids(measure.reporters))
        ).delete(synchronize_session=False)
    return len(measure.reporters)


def _told_ids(reporters: tuple[Recipient, ...]) -> list[int]:
    """The reporters a decision told (its snapshot). Only their reports are
    cleared, never every report on the target: one filed since the snapshot was
    taken is still open, and its reporter was never told, so it must not vanish
    unanswered. A reporter has at most one report per target (unique constraints)."""
    return [reporter.user_id for reporter in reporters]


def _review_measure(db: Session, review: Review, action: ModerationAction, *, ruling: Ruling) -> Measure:
    return Measure(
        action=action,
        reason=parse_reason(action, ruling.reason),
        moderator=ruling.moderator,
        user=review.author,
        details=ruling.details,
        target_id=review.id,
        content=review.text,
        reporters=review_reporters(db, review.id),
    )


def delete_review(db: Session, review: Review, ruling: Ruling, *, background_tasks) -> int:
    """Remove the review (its reactions and reports go with it); returns its
    author's id. Refused (404) when it's already gone."""
    target = lock_row(db, Review, review.id)
    if target is None:
        raise ActionRefused(404, "Review not found")
    measure = _review_measure(db, target, ModerationAction.review_removed, ruling=ruling)
    author_id = measure.user.id
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        db.delete(target)  # ORM delete cascades the review's reactions and reports
    return author_id


def dismiss_review_reports(db: Session, review: Review, ruling: Ruling, *, background_tasks) -> int:
    """Keep the review and clear its reports; returns how many reporters were
    told. Refused (404) when it's gone or has none."""
    target = lock_row(db, Review, review.id)
    if target is None:
        raise ActionRefused(404, "This review has no reports")
    measure = _review_measure(db, target, ModerationAction.review_report_dismissed, ruling=ruling)
    if not measure.reporters:
        raise ActionRefused(404, "This review has no reports")
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        db.query(ReviewReport).filter(
            ReviewReport.review_id == target.id, ReviewReport.reporter_id.in_(_told_ids(measure.reporters))
        ).delete(synchronize_session=False)
    return len(measure.reporters)


def dismiss_profile_reports(db: Session, user_id: int, ruling: Ruling, *, background_tasks) -> int:
    """Clear the reports on the profile; returns how many reporters were
    told. Refused (404) when the account is gone or has no reports."""
    user = lock_row(db, User, user_id)
    reporters = profile_reporters(db, user_id) if user is not None else ()
    if user is None or not reporters:
        raise ActionRefused(404, "This user has no reports")
    action = ModerationAction.profile_report_dismissed
    measure = Measure(
        action=action,
        reason=parse_reason(action, ruling.reason),
        moderator=ruling.moderator,
        user=user,
        details=ruling.details,
        reporters=reporters,
    )
    with moderation_transaction(db, background_tasks) as ledger:
        ledger.record(measure)
        db.query(UserReport).filter(
            UserReport.reported_user_id == user_id, UserReport.reporter_id.in_(_told_ids(reporters))
        ).delete(synchronize_session=False)
    return len(reporters)
