#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/22 01:51:02.963653
Revised: 2026/12/15 15:38:09.876267

The reason picker every moderation action in the admin panel carries, and
the decision it submits (moderation/reasons.py has the lists and the check
of the reason).
"""

import html
from dataclasses import dataclass

from fastapi import Depends, Form

from ...models import ModerationReason
from ...moderation.reasons import BREACH_REASONS, NOT_MODERATION, REASON_LABELS, Ruling
from ...users.auth import require_admin as _require_admin

# Shown as the first option where the action can also be routine admin work.
_NOT_MODERATION_LABEL = "Not a moderation measure"
# The facts for the user: stored as the decision's note and e-mailed, so bounded on the server too
# (the input's maxlength is only the browser's side).
DETAILS_MAX = 1000


@dataclass(frozen=True)
class DecisionForm:
    """What a moderator submitted with a POST: who decided, the reason
    picked, and the facts for the user."""

    admin_user: str
    reason: str
    details: str

    @property
    def ruling(self) -> Ruling:
        """The decision as the moderation services take it."""
        return Ruling(moderator=self.admin_user, reason=self.reason, details=self.details)


def decision_form(
    reason: str = Form(default=""),
    details: str = Form(default="", max_length=DETAILS_MAX),
    admin_user: str = Depends(_require_admin),
) -> DecisionForm:
    """FastAPI dependency: reads the decision fields of a moderation POST."""
    return DecisionForm(admin_user=admin_user, reason=reason, details=details)


def optional_decision_form(
    reason: str = Form(default=NOT_MODERATION),
    details: str = Form(default="", max_length=DETAILS_MAX),
    admin_user: str = Depends(_require_admin),
) -> DecisionForm:
    """As decision_form, for an action where "Not a moderation measure" is
    the default pick."""
    return DecisionForm(admin_user=admin_user, reason=reason, details=details)


def _reason_select(first_option: str, required: str) -> str:
    options = "".join(f'<option value="{r}">{html.escape(REASON_LABELS[r])}</option>' for r in BREACH_REASONS)
    return (
        f'<select class="action-input" name="reason" aria-label="Reason"{required}>{first_option}{options}</select>'
        '<input class="action-input" type="text" name="details" maxlength="1000"'
        ' aria-label="Facts for the user" placeholder="Facts for the user (optional)">'
    )


def measure_fields() -> str:
    """A required <select name="reason"> of breach reasons plus a free-text
    note, for a form that always applies a measure."""
    return _reason_select('<option value="" disabled selected>Reason&hellip;</option>', " required")


def optional_measure_fields() -> str:
    """The same picker led by "Not a moderation measure", for an action that
    can also be routine admin work. Not `required`: an empty first option
    would count as unpicked."""
    return _reason_select(f'<option value="{NOT_MODERATION}">{_NOT_MODERATION_LABEL}</option>', "")


def dismissal_fields() -> str:
    """Hidden "no breach" reason plus a free-text note, for a dismiss form."""
    return (
        f'<input type="hidden" name="reason" value="{ModerationReason.no_breach}">'
        '<input class="action-input" type="text" name="details" maxlength="1000"'
        ' aria-label="Why it breaks no rule" placeholder="Why it breaks no rule (optional)">'
    )
