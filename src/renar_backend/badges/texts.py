#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:52.151465
Revised: 2026/12/23 15:00:49.968731

The notification of an earned badge, in every app language. English is the
fallback for any other code. Data and one function: the rules are elsewhere.
"""

from typing import NamedTuple

from .catalog import BRONZE, GOLD, SILVER, Badge

EN = {
    "earned": "Badge earned: {name}",
    "days": "{n} days in a row",
    "tiers": {BRONZE: "Bronze", SILVER: "Silver", GOLD: "Gold"},
    "names": {
        "on_air": "On air",
        "binge": "Binge",
        "premiere_night": "Premiere night",
        "finale": "Finale",
        "daily_streak": "Daily streak",
    },
}
GL = {
    "earned": "Conseguiches unha insignia: {name}",
    "days": "{n} días seguidos",
    "tiers": {BRONZE: "Bronce", SILVER: "Prata", GOLD: "Ouro"},
    "names": {
        "on_air": "En antena",
        "binge": "Maratón",
        "premiere_night": "Noite de estrea",
        "finale": "Gran final",
        "daily_streak": "Racha diaria",
    },
}
PT = {
    "earned": "Ganhou uma insígnia: {name}",
    "days": "{n} dias seguidos",
    "tiers": {BRONZE: "Bronze", SILVER: "Prata", GOLD: "Ouro"},
    "names": {
        "on_air": "No ar",
        "binge": "Maratona",
        "premiere_night": "Noite de estreia",
        "finale": "Grande final",
        "daily_streak": "Sequência diária",
    },
}
ES = {
    "earned": "Has conseguido una insignia: {name}",
    "days": "{n} días seguidos",
    "tiers": {BRONZE: "Bronce", SILVER: "Plata", GOLD: "Oro"},
    "names": {
        "on_air": "En antena",
        "binge": "Maratón",
        "premiere_night": "Noche de estreno",
        "finale": "Gran final",
        "daily_streak": "Racha diaria",
    },
}
EO = {
    "earned": "Vi gajnis insignon: {name}",
    "days": "{n} sinsekvaj tagoj",
    "tiers": {BRONZE: "Bronzo", SILVER: "Arĝento", GOLD: "Oro"},
    "names": {
        "on_air": "En elsendo",
        "binge": "Maratono",
        "premiere_night": "Premiera nokto",
        "finale": "Granda finalo",
        "daily_streak": "Ĉiutaga sinsekvo",
    },
}
TEXTS = {"en": EN, "gl": GL, "pt": PT, "es": ES, "eo": EO}


class Message(NamedTuple):
    title: str
    body: str


def message(language: str | None, badge: Badge, tier: int, *, about: str | None) -> Message:
    """The notification of ``tier`` of ``badge``. ``about`` is the name of the
    title it was earned with, when the badge is about one."""
    t = TEXTS.get((language or "en").split("-")[0].lower(), EN)
    level = t["days"].format(n=tier) if badge.is_streak else t["tiers"][tier]
    body = f"{about} · {level}" if about else level
    return Message(t["earned"].format(name=t["names"][badge.code]), body)
