#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/22 01:51:02.558602
Revised: 2026/12/14 04:33:16.748774

The admin panel's labels for moderation actions and reasons, and which
reasons fit which action. English only: the admin panel is English. Also
the check of a picked reason, shared by the panel's forms and the server's
moderation commands.
"""

from dataclasses import dataclass

from ..models import ModerationAction, ModerationReason
from ..refusal import ActionRefused

# The pick for an action that can also be routine admin work (a username
# fix, an account deleted on request): it records no decision and sends no
# e-mail.
NOT_MODERATION = ""

REASON_LABELS: dict[ModerationReason, str] = {
    ModerationReason.illegal_content: "Illegal content",
    ModerationReason.no_rights: "No right to share it (e.g. copyright)",
    ModerationReason.harassment: "Harassment, threats, insults or impersonation",
    ModerationReason.hate_or_violence: "Hate speech, violence or self-harm",
    ModerationReason.child_sexual_content: "Sexual content involving minors",
    ModerationReason.spam: "Spam, advertising or bulk accounts",
    ModerationReason.circumvention: "Circumventing anti-abuse measures",
    ModerationReason.scraping: "Automated scraping",
    ModerationReason.disruption: "Disrupting the service",
    ModerationReason.no_breach: "No breach found",
    ModerationReason.parent_removed: "Comment it replies to removed",
}

ACTION_LABELS: dict[ModerationAction, str] = {
    ModerationAction.comment_removed: "Comment removed",
    ModerationAction.review_removed: "Review removed",
    ModerationAction.account_suspended: "Account suspended",
    ModerationAction.account_closed: "Account closed",
    ModerationAction.username_reset: "Username changed",
    ModerationAction.review_rights_withdrawn: "Review rights withdrawn",
    ModerationAction.comment_report_dismissed: "Comment report dismissed",
    ModerationAction.review_report_dismissed: "Review report dismissed",
    ModerationAction.profile_report_dismissed: "Profile report dismissed",
}

# A dismissed report found no breach; every other action is a measure and
# needs a breach as its reason.
DISMISSAL_ACTIONS = frozenset({
    ModerationAction.comment_report_dismissed,
    ModerationAction.review_report_dismissed,
    ModerationAction.profile_report_dismissed,
})
# Reasons the server records itself, never a moderator's pick: a reply removed
# with the comment it answers is not a breach by its author.
AUTOMATIC_REASONS = frozenset({ModerationReason.parent_removed})
BREACH_REASONS = tuple(
    r for r in ModerationReason if r is not ModerationReason.no_breach and r not in AUTOMATIC_REASONS
)


def reason_fits(action: ModerationAction, reason: ModerationReason) -> bool:
    """A dismissal's reason is always "no breach"; a measure's never is."""
    return (reason is ModerationReason.no_breach) == (action in DISMISSAL_ACTIONS)


@dataclass(frozen=True)
class Ruling:
    """What a moderator decided with: who (an admin's username, or ``shell``
    for a server command), the reason picked, and the facts for the user."""

    moderator: str
    reason: str
    details: str = ""


def parse_reason(action: ModerationAction, value: str) -> ModerationReason:
    """The picked reason; refused (422) when it isn't one, is one the server
    records itself, or doesn't fit the action (a measure needs a breach; a
    dismissal is always "no breach")."""
    try:
        reason = ModerationReason(value)
    except ValueError:
        raise ActionRefused(422, "Pick a reason for this decision") from None
    if reason in AUTOMATIC_REASONS or not reason_fits(action, reason):
        raise ActionRefused(422, "That reason doesn't fit this decision")
    return reason


def optional_reason(action: ModerationAction, value: str) -> ModerationReason | None:
    """Like parse_reason, but "Not a moderation measure" gives None."""
    return None if value == NOT_MODERATION else parse_reason(action, value)
