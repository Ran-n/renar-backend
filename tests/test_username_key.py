#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 15:39:03.275723
Revised: 2026/12/15 13:38:47.523827

users/username_key.py: which spellings count as the same name, and which new
names are refused outright (invisible characters, mixed alphabets).
"""

import importlib.util
from functools import cache
from pathlib import Path

import pytest
from hypothesis import given
from hypothesis import strategies as st

from renar_backend.constants import USERNAME_INVISIBLE, USERNAME_MIXED_SCRIPT
from renar_backend.users import username_key as username_key_module
from renar_backend.users.username_key import mixed_script, username_key, username_problem

pytestmark = pytest.mark.regression


@pytest.mark.parametrize(
    "spelling",
    [
        "alice",
        "Alice",
        "ALICE",
        " alice ",
        "\talice\n",
        "аlice",  # Cyrillic a
        "alicе",  # Cyrillic e
        "ａｌｉｃｅ",  # full-width letters
        "ali​ce",  # zero-width space
        "alice️",  # variation selector
    ],
)
def test_spellings_of_one_name_share_its_key(spelling):
    assert username_key(spelling) == username_key("alice")


@pytest.mark.parametrize(("one", "other"), [("b0b", "bob"), ("rn", "m"), ("Straße", "strasse"), ("José", "José")])
def test_look_alike_sequences_share_a_key(one, other):
    assert username_key(one) == username_key(other)


@pytest.mark.parametrize(("one", "other"), [("alice", "alicia"), ("bob", "rob"), ("anna", "ana"), ("user_1", "user_2")])
def test_different_names_keep_different_keys(one, other):
    assert username_key(one) != username_key(other)


@given(st.text(max_size=60))
def test_a_key_is_its_own_key(name):
    key = username_key(name)
    assert username_key(key) == key


@pytest.mark.parametrize("name", ["аlice", "abа", "αlpha", "ΑΒC"])
def test_latin_mixed_with_cyrillic_or_greek_is_mixed(name):
    assert mixed_script(name)


@pytest.mark.parametrize(
    "name",
    [
        "alice_99",
        "алиса",  # all Cyrillic
        "ψυχή",  # all Greek
        "山田たろう",  # Han with Hiragana
        "tanaka太郎",  # Latin with Han
        "한국人",  # Hangul with Han
        "José-2",
    ],
)
def test_one_alphabet_or_an_allowed_mix_is_not_mixed(name):
    assert not mixed_script(name)


@pytest.mark.parametrize(
    ("name", "problem"),
    [
        ("bob​", USERNAME_INVISIBLE),
        ("bo\u0007b", USERNAME_INVISIBLE),
        ("‮bob", USERNAME_INVISIBLE),
        ("️️️", USERNAME_INVISIBLE),
        ("bоb", USERNAME_MIXED_SCRIPT),
        ("bob", None),
        ("Bob Smith", None),
    ],
)
def test_username_problem_names_what_is_wrong(name, problem):
    assert username_problem(name) == problem


def test_a_code_point_no_script_lists_is_unknown():
    assert username_key_module._script("\U0010ffff") == "Unknown"


def test_the_folding_stops_after_its_round_limit(monkeypatch):
    monkeypatch.setattr(username_key_module, "_MAX_ROUNDS", 1)
    assert username_key("b0b") == "bob"  # one round: the zero became O, folded to o
    monkeypatch.setattr(username_key_module, "_MAX_ROUNDS", 0)
    assert username_key("B0B") == "b0b"  # no round: only case and width folded


@pytest.fixture(scope="module")  # hypothesis refuses a function-scoped fixture on a @given test
def warm_keys():
    """Both keys with their confusables table already read: the first read takes
    longer than hypothesis's deadline, and is no part of what the property checks."""
    _migration().username_key("warm")
    username_key("warm")


@given(name=st.text(max_size=30))
def test_the_migrations_frozen_copy_agrees_with_the_key(warm_keys, name):
    assert _migration().username_key(name) == username_key(name)


@cache
def _migration():
    path = Path(__file__).parents[1] / "alembic" / "versions" / "872c8f8d95b8_username_keys.py"
    spec = importlib.util.spec_from_file_location("migration_872c8f8d95b8", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module
