#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:24.008118
Revised: 2026/12/15 02:34:03.338562

Decisions on reported content, run on the server host (over SSH on prod):
the same functions as the admin panel's buttons (moderation/
content_measures.py, moderation/resend.py), with ``shell`` as the moderator.

``uv run comment-delete <id> --reason <rule>`` and ``review-delete <id>
--reason <rule>`` remove the content and e-mail its author the reasons;
``comment-dismiss <id>``, ``review-dismiss <id>`` and ``profile-dismiss
<username>`` keep it, clear its reports and tell each reporter no rule was
broken. ``decision-resend <id>`` sends a failed, unsent or lost statement of
reasons again. The e-mails are sent before the command exits. An unknown id,
content with no reports or a statement that can't be sent again exits 1
with the reason.
"""

import argparse
import logging
from datetime import timedelta

from sqlalchemy.orm import Session

from . import cli_support as cli
from .models import Comment, MailStatus, ModerationDecision, ModerationReason, Review, utcnow
from .moderation.decisions import SEND_CLAIM_SECONDS
from .moderation.reasons import Ruling
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


def _target(db: Session, model, target_id: int):
    found = db.get(model, target_id)
    if found is None:
        raise ActionRefused(404, f"no {model.__name__.lower()} has id {target_id}")
    return found


def _content_parser(prog: str, description: str) -> argparse.ArgumentParser:
    parser = cli.parser(prog, description)
    parser.add_argument("id", type=int)
    return parser


def _dismissal(args: argparse.Namespace) -> Ruling:
    return Ruling(moderator=cli.SHELL, reason=ModerationReason.no_breach.value, details=args.details)


def comment_delete_main(argv: list[str] | None = None) -> int:
    from .moderation import content_measures

    parser = _content_parser("comment-delete", "Remove a comment and e-mail its author the reasons.")
    cli.add_measure_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        comment = _target(db, Comment, args.id)
        author_id = content_measures.delete_comment(db, comment, cli.ruling(args), background_tasks=cli.RunNow())
        _log.info("admin=%s deleted comment id=%s author id=%s", cli.SHELL, args.id, author_id)
        return f"Removed comment {args.id} (author id {author_id})."

    return cli.run("comment-delete", act)


def comment_dismiss_main(argv: list[str] | None = None) -> int:
    from .moderation import content_measures

    parser = _content_parser("comment-dismiss", "Keep a reported comment and clear its reports.")
    parser.add_argument("--details", default="", help="why it breaks no rule, for the reporters")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        comment = _target(db, Comment, args.id)
        told = content_measures.dismiss_comment_reports(db, comment, _dismissal(args), background_tasks=cli.RunNow())
        _log.info("admin=%s dismissed %d report(s) on comment id=%s", cli.SHELL, told, args.id)
        return f"Dismissed {told} report(s) on comment {args.id}."

    return cli.run("comment-dismiss", act)


def review_delete_main(argv: list[str] | None = None) -> int:
    from .moderation import content_measures

    parser = _content_parser("review-delete", "Remove a review and e-mail its author the reasons.")
    cli.add_measure_args(parser)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        review = _target(db, Review, args.id)
        author_id = content_measures.delete_review(db, review, cli.ruling(args), background_tasks=cli.RunNow())
        _log.info("admin=%s deleted review id=%s author id=%s", cli.SHELL, args.id, author_id)
        return f"Removed review {args.id} (author id {author_id})."

    return cli.run("review-delete", act)


def review_dismiss_main(argv: list[str] | None = None) -> int:
    from .moderation import content_measures

    parser = _content_parser("review-dismiss", "Keep a reported review and clear its reports.")
    parser.add_argument("--details", default="", help="why it breaks no rule, for the reporters")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        review = _target(db, Review, args.id)
        told = content_measures.dismiss_review_reports(db, review, _dismissal(args), background_tasks=cli.RunNow())
        _log.info("admin=%s dismissed %d report(s) on review id=%s", cli.SHELL, told, args.id)
        return f"Dismissed {told} report(s) on review {args.id}."

    return cli.run("review-dismiss", act)


def profile_dismiss_main(argv: list[str] | None = None) -> int:
    from .moderation import content_measures

    parser = cli.parser("profile-dismiss", "Clear the reports on an account's profile.")
    parser.add_argument("username")
    parser.add_argument("--details", default="", help="why it breaks no rule, for the reporters")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        user = cli.user_named(db, args.username)
        told = content_measures.dismiss_profile_reports(db, user.id, _dismissal(args), background_tasks=cli.RunNow())
        _log.info("admin=%s dismissed %d report(s) on user id=%s", cli.SHELL, told, user.id)
        return f"Dismissed {told} report(s) on the profile of {user.username!r} (id {user.id})."

    return cli.run("profile-dismiss", act)


def _refuse_while_maybe_sending(db: Session, decision_id: int) -> None:
    """A command can't see the server's sends: a statement still pending
    and recent may be going out right now, so it waits for the claim to
    lapse rather than send it twice."""
    decision = db.get(ModerationDecision, decision_id)
    if decision is None or decision.email_status is not MailStatus.pending:
        return
    if utcnow() - decision.created_at < timedelta(seconds=SEND_CLAIM_SECONDS):
        raise ActionRefused(409, f"the server may still be sending it; try again in {SEND_CLAIM_SECONDS // 60} minutes")


def decision_resend_main(argv: list[str] | None = None) -> int:
    from .moderation import resend

    parser = cli.parser("decision-resend", "Send a decision's statement of reasons again.")
    parser.add_argument("id", type=int)
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        _refuse_while_maybe_sending(db, args.id)
        resend.resend(db, args.id, background_tasks=cli.RunNow())
        _log.info("admin=%s resent the statement of decision id=%s", cli.SHELL, args.id)
        # the send ran in its own session: read the row again, not this session's copy
        status = db.get(ModerationDecision, args.id, populate_existing=True).email_status
        return f"Sent the statement of decision {args.id} again: {status.value}."

    return cli.run("decision-resend", act)


comment_delete = cli.entry(comment_delete_main)
comment_dismiss = cli.entry(comment_dismiss_main)
review_delete = cli.entry(review_delete_main)
review_dismiss = cli.entry(review_dismiss_main)
profile_dismiss = cli.entry(profile_dismiss_main)
decision_resend = cli.entry(decision_resend_main)
