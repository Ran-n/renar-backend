#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:57.110765
Revised: 2026/12/25 15:41:02.421307

Writes the letter tables the Rust server reads names and addresses with:
``uv run python rust/scripts/unicode_tables.py``.

They are Python's own (its Unicode version is in the files), so both servers make the same key of every name, the
same stored form of every address, and refuse the same characters. The look-alikes and the alphabets come from
src/renar_backend/users/unicode, which both read.
"""

import sys
import unicodedata
from collections.abc import Callable, Iterator

import idna.idnadata
from throwaway import RUST

DATA = RUST / "crates/model/auth/data"
_CHARACTERS = [chr(point) for point in range(sys.maxunicode + 1)]
_REFUSED = frozenset({"Cc", "Cf", "Cs", "Co", "Cn", "Zl", "Zp"})
_CAPITAL_SIGMA, _LAST_SIGMA = "\u03a3", "\u03c2"


def _hex(text: str) -> str:
    return " ".join(f"{ord(char):04X}" for char in text)


def _spans(kind: str, belongs: Callable[[str], bool]) -> Iterator[str]:
    """`kind;first..last` for every run of characters that belong."""
    start = None
    for char in [*_CHARACTERS, None]:
        if char is not None and belongs(char):
            start = start or char
            last = char
        elif start is not None:
            yield f"{kind};{_hex(start)}..{_hex(last)}"
            start = None


def _is_cased(char: str) -> bool:
    """A letter with a case, which makes a capital sigma after it the last of its word."""
    return (char + _CAPITAL_SIGMA).lower().endswith(_LAST_SIGMA)


def _is_skipped(char: str) -> bool:
    """A sign that a word's end is looked for past, such as an apostrophe."""
    return not _is_cased(char) and ("a" + char + _CAPITAL_SIGMA).lower().endswith(_LAST_SIGMA)


def _is_domain_letter(char: str) -> bool:
    """A letter IDNA 2008 lets into a domain name, always or in some places."""
    classes = idna.idnadata.codepoint_classes
    allowed = (classes[name] for name in ("PVALID", "CONTEXTJ", "CONTEXTO"))
    return any(idna.intranges.intranges_contain(ord(char), letters) for letters in allowed)


def _folding() -> list[str]:
    folds = [f"fold;{_hex(char)};{_hex(char.casefold())}" for char in _CHARACTERS if char.casefold() != char]
    hidden = [f"hidden;{_hex(char)}" for char in _CHARACTERS if unicodedata.category(char) == "Cf"]
    return [*folds, *hidden]


def _classes() -> list[str]:
    lower = [f"lower;{_hex(char)};{_hex(char.lower())}" for char in _CHARACTERS if char.lower() != char]
    dotted = [char for char in _CHARACTERS if "002E" in unicodedata.decomposition(char).split(" ")]
    return [
        *lower,
        *_spans("cased", _is_cased),
        *_spans("skipped", _is_skipped),
        *_spans("refused", lambda char: unicodedata.category(char) in _REFUSED),
        *_spans("space", lambda char: unicodedata.category(char) == "Zs"),
        *_spans("mark", lambda char: unicodedata.category(char)[0] == "M"),
        *_spans("dotted", lambda char: char in dotted),
        *_spans("domain", _is_domain_letter),
    ]


def _names() -> list[str]:
    """The names of the characters a refusal can't show as they are."""
    unseen = [char for char in _CHARACTERS if unicodedata.category(char)[0] in "MZC"]
    return [f"{_hex(char)};{unicodedata.name(char)}" for char in unseen if unicodedata.name(char, "")]


def _write(name: str, about: str, lines: list[str]) -> None:
    header = f"# Unicode {unicodedata.unidata_version}: {about}"
    DATA.mkdir(parents=True, exist_ok=True)
    (DATA / name).write_text("\n".join([header, *lines]) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {len(lines)} lines to {name}")


def main() -> None:
    _write("folding.txt", "case folding, and the characters of category Cf", _folding())
    _write("letters.txt", "small letters, and which characters belong to what", _classes())
    _write("names.txt", "the names of characters that can't be shown", _names())


if __name__ == "__main__":
    main()
