#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:24.457758
Revised: 2026/12/23 15:00:46.385289

The badge catalog: unique codes, rising thresholds, the card rule, the streak's
endless milestones, and a name for every badge in every language.
"""

from itertools import islice

import pytest

from renar_backend.badges import texts
from renar_backend.badges.catalog import (
    BINGE,
    BRONZE,
    CATALOG,
    DAILY_STREAK,
    GOLD,
    SILVER,
    Badge,
    Subject,
    by_code,
)


def test_every_badge_and_its_thresholds():
    assert {code: (badge.subject.value, badge.thresholds) for code, badge in CATALOG.items()} == {
        "on_air": ("title", (5, 10, 20)),
        "binge": ("title", (5, 10, 20)),
        "premiere_night": ("none", (1, 5, 10)),
        "finale": ("none", (1, 5, 10)),
        "daily_streak": ("none", ()),
    }


def test_a_code_used_twice_is_refused():
    with pytest.raises(ValueError, match="binge"):
        by_code((BINGE, BINGE))


def test_bronze_opens_no_card_and_the_rest_do():
    assert [BINGE.opens_card(tier) for tier in (BRONZE, SILVER, GOLD)] == [False, True, True]
    assert DAILY_STREAK.opens_card(7)
    assert Badge("once", Subject.none, (1,)).opens_card(BRONZE), "a badge without tiers always has its card"


def test_the_streak_goes_on_every_year():
    assert [tier for tier, _needed in islice(DAILY_STREAK.steps(), 6)] == [7, 30, 100, 365, 730, 1095]
    assert DAILY_STREAK.needed(730) == 730
    assert BINGE.needed(SILVER) == 10


@pytest.mark.parametrize("language", texts.TEXTS)
def test_every_badge_has_a_name_in_every_language(language):
    assert set(texts.TEXTS[language]["names"]) == set(CATALOG)
    assert set(texts.TEXTS[language]["tiers"]) == {BRONZE, SILVER, GOLD}


def test_the_message_names_the_badge_the_title_and_the_tier():
    assert texts.message("gl", BINGE, SILVER, about="Dark") == (
        "Conseguiches unha insignia: Maratón",
        "Dark · Prata",
    )
    assert texts.message("pt-BR", DAILY_STREAK, 30, about=None).body == "30 dias seguidos"
    assert texts.message(None, BINGE, GOLD, about=None) == ("Badge earned: Binge", "Gold")
    assert texts.message("xx", BINGE, GOLD, about=None).title == "Badge earned: Binge"
