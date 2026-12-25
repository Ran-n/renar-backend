#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:57.110765
Revised: 2026/12/25 14:35:57.110765

Writes the letter tables the Rust server folds usernames with: ``uv run python rust/scripts/unicode_tables.py``.

They are Python's own (its Unicode version is in the file), so both servers make the same key of every name. The
look-alikes come from src/renar_backend/users/unicode, which both read.
"""

import sys
import unicodedata

from throwaway import RUST

TABLE = RUST / "crates/model/auth/data/folding.txt"


def _hex(text: str) -> str:
    return " ".join(f"{ord(char):04X}" for char in text)


def main() -> None:
    characters = [chr(point) for point in range(sys.maxunicode + 1)]
    folds = [f"fold;{_hex(char)};{_hex(char.casefold())}" for char in characters if char.casefold() != char]
    hidden = [f"hidden;{_hex(char)}" for char in characters if unicodedata.category(char) == "Cf"]
    header = f"# Unicode {unicodedata.unidata_version}: case folding, and the characters of category Cf"
    TABLE.parent.mkdir(parents=True, exist_ok=True)
    TABLE.write_text("\n".join([header, *folds, *hidden]) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {len(folds)} folds and {len(hidden)} hidden characters")


if __name__ == "__main__":
    main()
