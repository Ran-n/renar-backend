#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:46:14.006950
Revised: 2026/12/07 15:39:19.168121

Item 63, property: after any sequence of marks, unmarks, episode runtime changes and show
runtime changes, every user's trigger-kept total equals the from-scratch total."""

import random
from dataclasses import dataclass

import pytest
from _correction_helpers import assert_agrees, make_entry, make_show, make_user, make_watches

from renar_backend.database import SessionLocal
from renar_backend.models import Episode

pytestmark = pytest.mark.regression

EPISODES = 5
STEPS = 30
EPISODE_RUNTIMES = [None, 20, 45, 90]
SHOW_RUNTIMES = [None, 30, 60]


@dataclass(frozen=True)
class _World:
    """The rows a random step acts on: one library entry per user, the show and its episodes."""

    items: list
    title: object
    episodes: list


def _step(rng: random.Random, db, world: _World) -> None:
    items, title, episodes = world.items, world.title, world.episodes
    action = rng.choice(["mark", "unmark", "episode_runtime", "show_runtime"])
    if action == "mark":
        item = items[rng.randrange(len(items))]
        watched = {w.episode for w in item.episode_watches}
        free = [n for n in range(1, EPISODES + 1) if n not in watched]
        if free:
            make_watches(db, item, rng.choice(free))
    elif action == "unmark":
        item = items[rng.randrange(len(items))]
        if item.episode_watches:
            victim = rng.choice(item.episode_watches)
            db.delete(victim)
            item.episodes_watched = max(0, (item.episodes_watched or 0) - 1)
            db.flush()
    elif action == "episode_runtime":
        rng.choice(episodes).runtime_minutes = rng.choice(EPISODE_RUNTIMES)
    else:
        title.runtime_minutes = rng.choice(SHOW_RUNTIMES)


@pytest.mark.parametrize("seed", range(6))
def test_any_sequence_keeps_every_total_equal_to_the_recomputed_one(seed):
    rng = random.Random(seed)
    db = SessionLocal()
    try:
        users = [make_user(db) for _ in range(3)]
        title = make_show(db, f"Property {seed}", 40, episodes=[None] * EPISODES)
        episodes = db.query(Episode).filter(Episode.title_id == title.id).order_by(Episode.episode_number).all()
        items = [make_entry(db, user, title) for user in users]
        for _ in range(STEPS):
            _step(rng, db, _World(items, title, episodes))
            db.flush()
            for user in users:
                assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()
