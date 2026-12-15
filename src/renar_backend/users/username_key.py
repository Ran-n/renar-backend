#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 15:39:03.209573
Revised: 2026/12/09 18:01:19.458594

What makes two usernames "the same name", and which names are refused outright.

``username_key`` folds a name to the form the database keeps unique
(``users.username_key``): Unicode compatibility forms (NFKC), invisible
characters removed, surrounding spaces trimmed, letter case folded, and every
look-alike letter replaced by its prototype from the Unicode confusables table
(the "skeleton" of UTS #39, https://www.unicode.org/reports/tr39/). So
``Alice``, ``alice ``, ``ALICE`` and ``аlice`` (Cyrillic ``а``) share a key and
only one account may hold it.

``username_problem`` names what is wrong with a new name the key can't fix:
control or invisible characters, or letters of alphabets that don't belong
together (Latin with Cyrillic, say), refused per UTS #39's "highly
restrictive" level.

The tables are Unicode's own files, kept verbatim in
``users/unicode/<UNICODE_VERSION>/`` (Unicode License v3). Moving to a newer
version changes what keys mean: add its folder next to the old one (never
delete one; a migration reads it) and ship a migration that recomputes
``users.username_key`` and ``released_usernames.username_key`` in the same
commit.
Nothing here logs: it runs on every sign-in and signup.
"""

import unicodedata
from bisect import bisect_right
from functools import cache
from importlib.resources import files

from ..constants import USERNAME_INVISIBLE, USERNAME_MIXED_SCRIPT

# The Unicode version of the tables in users/unicode/<version>/. A new
# version goes in a folder of its own, the old one stays: migration
# 872c8f8d95b8 reads 18.0.0 for good.
UNICODE_VERSION = "18.0.0"
_DATA = files(__package__) / "unicode" / UNICODE_VERSION

# Default_Ignorable_Code_Point characters outside the Cf category (which is
# removed whole): combining grapheme joiner, Hangul fillers, Khmer inherent
# vowels, Mongolian variation selectors, variation selectors.
_IGNORABLE_RANGES = (
    (0x034F, 0x034F),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFFA0, 0xFFA0),
    (0xE0100, 0xE01EF),
)

# Categories no name may contain: control, format (zero-width and direction
# marks), surrogate, private use, unassigned, line and paragraph separators.
_REFUSED_CATEGORIES = frozenset({"Cc", "Cf", "Cs", "Co", "Cn", "Zl", "Zp"})

# Script values that go with any script: digits, punctuation, combining marks.
_ANY_SCRIPT = frozenset({"Common", "Inherited", "Unknown"})

# The mixes UTS #39 "highly restrictive" allows besides a single script:
# Japanese, Chinese with Bopomofo, and Korean, each with Latin.
_ALLOWED_MIXES = (
    frozenset({"Latin", "Han", "Hiragana", "Katakana"}),
    frozenset({"Latin", "Han", "Bopomofo"}),
    frozenset({"Latin", "Han", "Hangul"}),
)

# Folding a prototype can expose another look-alike (DIGIT ZERO maps to
# capital O, which folds to o): repeat until the key stops changing.
_MAX_ROUNDS = 8


def _data_lines(name: str):
    """The data part of each non-blank line of a Unicode data file, split on ``;``."""
    for line in (_DATA / name).read_text(encoding="utf-8-sig").splitlines():
        data = line.split("#", 1)[0].strip()
        if data:
            yield [part.strip() for part in data.split(";")]


def _chars(code_points: str) -> str:
    return "".join(chr(int(code, 16)) for code in code_points.split())


@cache
def _prototypes() -> dict[str, str]:
    """confusables.txt: each look-alike character and the prototype it stands for."""
    return {_chars(fields[0]): _chars(fields[1]) for fields in _data_lines("confusables.txt")}


@cache
def _script_table() -> tuple[list[int], list[tuple[int, int, str]]]:
    """Scripts.txt as sorted ranges, with their first code points for bisect."""
    ranges = []
    for span, script in _data_lines("Scripts.txt"):
        first, _, last = span.partition("..")
        ranges.append((int(first, 16), int(last or first, 16), script))
    ranges.sort()
    return [first for first, _, _ in ranges], ranges


def _script(char: str) -> str:
    starts, ranges = _script_table()
    index = bisect_right(starts, ord(char)) - 1
    if index >= 0 and ranges[index][1] >= ord(char):
        return ranges[index][2]
    return "Unknown"


def _ignorable(char: str) -> bool:
    point = ord(char)
    return unicodedata.category(char) == "Cf" or any(first <= point <= last for first, last in _IGNORABLE_RANGES)


def _fold(text: str) -> str:
    return "".join(char for char in text if not _ignorable(char)).strip().casefold()


def _skeleton(text: str) -> str:
    table = _prototypes()
    mapped = "".join(table.get(char, char) for char in unicodedata.normalize("NFD", text))
    return unicodedata.normalize("NFD", mapped)


def username_key(name: str) -> str:
    """The form two names share when they count as the same name. Idempotent:
    a key is its own key."""
    key = _fold(unicodedata.normalize("NFKC", name))
    for _ in range(_MAX_ROUNDS):
        folded = _fold(unicodedata.normalize("NFKC", _skeleton(key)))
        if folded == key:
            break
        key = folded
    return key


def mixed_script(name: str) -> bool:
    """True when the name's letters come from alphabets that don't go together."""
    scripts = {_script(char) for char in unicodedata.normalize("NFKC", name)} - _ANY_SCRIPT
    return len(scripts) > 1 and not any(scripts <= mix for mix in _ALLOWED_MIXES)


def username_problem(name: str) -> str | None:
    """Why a new username is refused before any uniqueness check, or None."""
    if any(unicodedata.category(char) in _REFUSED_CATEGORIES for char in name) or not username_key(name):
        return USERNAME_INVISIBLE
    if mixed_script(name):
        return USERNAME_MIXED_SCRIPT
    return None
