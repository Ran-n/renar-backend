#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:24:34.538337
Revised: 2026/12/15 01:24:34.538337

Regression tests for a Renar-export root comment's scope: a film or a book has
no season or episode, and a season and an episode are given together, as the
live comment API requires. A root comment that breaks this is skipped and
counted, and its replies go with it.
"""

import pytest
from test_renar_import import _full_7z, _import_into

pytestmark = pytest.mark.regression


def _root(source: str, ref: str, **fields) -> dict:
    return {"source": source, "ref": ref, "title": "Title", "text": "a comment", "parent_id": None, **fields}


def test_a_film_root_with_a_season_and_episode_is_skipped_and_counted(client, alice):
    _, headers = alice
    comments = [_root("films", "603", id="f-1", season=1, episode=1)]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 0
    assert summary["comments_skipped"] == 1


def test_a_show_root_with_a_season_but_no_episode_is_skipped_and_counted(client, alice):
    _, headers = alice
    comments = [_root("series", "555", id="s-1", season=2)]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 0
    assert summary["comments_skipped"] == 1


def test_a_show_root_with_an_episode_but_no_season_drops_its_replies_too(client, alice):
    _, headers = alice
    comments = [
        _root("series", "555", id="s-2", episode=3),
        {"id": "s-3", "text": "reply", "parent_id": "s-2"},
    ]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 0
    assert summary["comments_skipped"] == 2


def test_a_show_root_with_a_season_and_an_episode_is_kept(client, alice):
    _, headers = alice
    comments = [_root("series", "555", id="s-4", season=2, episode=3)]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 1
    assert summary["comments_skipped"] == 0


def test_a_show_root_with_neither_season_nor_episode_is_kept(client, alice):
    _, headers = alice
    comments = [_root("series", "555", id="s-5")]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 1
    assert summary["comments_skipped"] == 0
