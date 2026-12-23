#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:25:14.175174
Revised: 2026/12/23 15:00:44.231639

Premium feature rules: the color palette users may pick from and the
derivation of the "flair" (badge + colors) every user payload carries.

The palette is server-defined: a list of suggested colors, each readable on
both the light and the dark theme. A write accepts any #rrggbb color, not
only the palette's (schemas/auth.py). The frontend fetches the palette from
GET /premium/palette instead of duplicating the list.

Also each perk's site-wide switch (``switch_feature``), which the admin
Premium Features page and the ``site-premium`` command both use.
"""

from collections.abc import Collection
from typing import Literal, get_args

from sqlalchemy.orm import Session

from .. import site_settings
from ..models import User
from ..refusal import ActionRefused

# Radix-scale step-9 accents (saturated enough to read as color on white and
# on near-black backgrounds alike), plus true black/white/grey. The frontend
# gives every ring and username render a theme-contrasting hairline/halo so
# the neutrals stay legible instead of vanishing into a same-toned surface.
PALETTE: tuple[str, ...] = (
    "#E5484D",  # red
    "#E93D82",  # crimson
    "#D6409F",  # pink
    "#AB4ABA",  # plum
    "#6E56CF",  # violet
    "#3E63DD",  # indigo
    "#0090FF",  # blue
    "#00A2C7",  # cyan
    "#12A594",  # teal
    "#46A758",  # green
    "#F76B15",  # orange
    "#FFB224",  # amber
    "#000000",  # black
    "#FFFFFF",  # white
    "#8B8D98",  # grey
)


# Mirrors the frontend's THEMES dict in renar_frontend/themes.py — keep the
# two in sync. Only "gruvbox" is free; the rest require an active subscription.
FREE_THEMES: frozenset[str] = frozenset({"gruvbox"})
THEME_NAMES: frozenset[str] = FREE_THEMES | frozenset({
    "gruvbox_hard",
    "gruvbox_light",
    "midnight",
    "light",
    "nord",
    "dracula",
    "solarized_light",
    "solarized_dark",
    "catppuccin",
    "monokai",
    "one_dark",
    "everforest",
    "everforest_light",
    "catppuccin_latte",
    "ayu_dark",
    "ayu_light",
})


# Home screen "continue watching" progress indicator style. Only "rings" is
# free; "capsule" and "chips" require an active subscription, same gate as
# non-free themes (enforced in the /auth/profile route, not here).
FREE_PROGRESS_STYLES: frozenset[str] = frozenset({"rings"})
PROGRESS_STYLES: frozenset[str] = FREE_PROGRESS_STYLES | frozenset({"capsule", "chips"})


# Season/episode label format shown next to episode titles. Only "cross"
# ("1×05") is free; "standard" (localized S/E-style abbreviation, e.g.
# "T01E05" where the local word for season starts with T), "literal" (always
# the English "S01E05", regardless of language) and "verbose" ("Season 1 ·
# Episode 5") require an active subscription, same gate as theme/progress
# style (enforced in the /auth/profile route, not here).
FREE_EPISODE_LABEL_STYLES: frozenset[str] = frozenset({"cross"})
EPISODE_LABEL_STYLES: frozenset[str] = FREE_EPISODE_LABEL_STYLES | frozenset({"standard", "literal", "verbose"})


# One admin-toggleable perk each; the site_settings column for a given
# name is f"premium_{name}_enabled" (see SiteSettings in models.py).
PremiumFeature = Literal[
    "style",
    "verification",
    "background",
    "themes",
    "progress_style",
    "episode_label",
    "ranking",
    "badge_progress",
    "badge_showcase",
]
PREMIUM_FEATURES: tuple[str, ...] = get_args(PremiumFeature)


def feature_enabled(feature: PremiumFeature) -> bool:
    """Whether the admin has this specific premium perk switched on
    site-wide, independent of any individual user's subscription."""
    return getattr(site_settings.current(), f"premium_{feature}_enabled")


def switch_feature(db: Session, feature: str, *, enabled: bool) -> None:
    """Turn one perk on or off for everyone; the users' own premium_until
    dates are kept. This process sees it at once, another within
    site_settings' TTL."""
    if feature not in PREMIUM_FEATURES:
        raise ActionRefused(422, "Unknown premium feature")
    setattr(site_settings.get_site_settings(db), f"premium_{feature}_enabled", enabled)
    db.commit()
    site_settings.invalidate()


def premium_active(user: User, feature: PremiumFeature) -> bool:
    """Whether this user should get the given premium perk right now —
    both an unexpired subscription and that perk's admin toggle must hold."""
    return user.is_premium and feature_enabled(feature)


# Profile choices only an active subscription may make: field, its free
# values, the perk gating the rest, and how a refusal names it. PATCH
# /auth/profile refuses the others; the Renar import skips them.
PREMIUM_PROFILE_CHOICES: tuple[tuple[str, frozenset[str], PremiumFeature, str], ...] = (
    ("theme", FREE_THEMES, "themes", "theme"),
    ("home_progress_style", FREE_PROGRESS_STYLES, "progress_style", "progress style"),
    ("episode_label_style", FREE_EPISODE_LABEL_STYLES, "episode_label", "episode label style"),
)


def profile_choice_allowed(user: User, field: str, value: object) -> bool:
    """Whether ``user`` may hold ``value`` in the profile setting ``field`` now."""
    for name, free_values, feature, _label in PREMIUM_PROFILE_CHOICES:
        if name == field:
            return value in free_values or premium_active(user, feature)
    return True


def flair(user: User, reviewer_ids: Collection[int] = ()) -> dict:
    """Badge + effective colors for public payloads (comments, profiles,
    feed), plus is_reviewer — an orthogonal reviewer-whitelist indicator
    shown alongside (never instead of) the premium/verified badge — and
    is_tester, the closed-test mark, which outlives premium. Colors
    and the banner are each served only while premium and their own perk are
    active — the stored choice survives a lapse but stops rendering everywhere.

    `reviewer_ids` is the set of user ids on the ReviewWhitelist. It must be
    passed in by the caller: this function stays db-free, so callers doing it
    for a whole list batch run that query once (see routers/reviews.py's
    reviewer_ids) instead of once per user.
    """
    active = premium_active(user, "style")
    is_reviewer = user.id in reviewer_ids
    return {
        "badge": user.badge,
        "ring_color": user.ring_color if active else None,
        "name_color": user.name_color if active else None,
        "background": user.background if premium_active(user, "background") else None,
        "is_reviewer": is_reviewer,
        "is_tester": user.is_tester,
    }
