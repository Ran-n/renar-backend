#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 15:39:03.243046
Revised: 2026/12/09 18:01:19.430527

username keys

``users.username_key`` and ``released_usernames.username_key``: the form two
usernames share when they count as the same name (case, surrounding spaces and
look-alike letters folded, users/username_key.py). Each row's key is computed
here; ``users.username_key`` then becomes unique, so ``bob`` can't be created
next to ``Bob``.

Accounts that already share a key stop the upgrade with their names and ids,
and nothing changes: rename one of each group in the panel (Users, open the
account, edit) and run the upgrade again.

The key's rule is frozen below. Its table, Unicode's confusables.txt, is far
too large to copy here, so this reads the 18.0.0 copy kept in the package
(users/unicode/18.0.0/), which is never changed or removed: a newer Unicode
version goes in a folder of its own, with a migration that recomputes both
columns.

Downgrade drops both columns.

Revision ID: 872c8f8d95b8
Revises: d4e7a1c09b52
Create Date: 2026-12-09 16:00:00.000000

"""

import unicodedata
from collections import defaultdict
from collections.abc import Sequence
from functools import cache
from importlib.resources import files

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "872c8f8d95b8"
down_revision: str | Sequence[str] | None = "d4e7a1c09b52"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_TABLES = ("users", "released_usernames")

# Frozen copy of users/username_key.py's username_key as of this revision.
_CONFUSABLES = ("renar_backend.users", "unicode/18.0.0/confusables.txt")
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
_MAX_ROUNDS = 8


def _chars(code_points: str) -> str:
    return "".join(chr(int(code, 16)) for code in code_points.split())


@cache
def _prototypes() -> dict[str, str]:
    package, name = _CONFUSABLES
    table = {}
    for line in files(package).joinpath(name).read_text(encoding="utf-8-sig").splitlines():
        data = line.split("#", 1)[0].strip()
        if data:
            fields = [part.strip() for part in data.split(";")]
            table[_chars(fields[0])] = _chars(fields[1])
    return table


def _fold(text: str) -> str:
    def ignorable(char: str) -> bool:
        point = ord(char)
        return unicodedata.category(char) == "Cf" or any(low <= point <= high for low, high in _IGNORABLE_RANGES)

    return "".join(char for char in text if not ignorable(char)).strip().casefold()


def _skeleton(text: str) -> str:
    table = _prototypes()
    return unicodedata.normalize("NFD", "".join(table.get(c, c) for c in unicodedata.normalize("NFD", text)))


def username_key(name: str) -> str:
    key = _fold(unicodedata.normalize("NFKC", name))
    for _ in range(_MAX_ROUNDS):
        folded = _fold(unicodedata.normalize("NFKC", _skeleton(key)))
        if folded == key:
            break
        key = folded
    return key


def _keys(bind, table: str) -> dict[int, str]:
    rows = bind.execute(sa.text(f"SELECT id, username FROM {table}"))
    return {row_id: username_key(name) for row_id, name in rows}


def _clashes(bind, keys: dict[int, str]) -> list[str]:
    """Each group of accounts sharing a key, as 'name (id), name (id)'."""
    names = dict(bind.execute(sa.text("SELECT id, username FROM users")).all())
    groups: defaultdict[str, list[int]] = defaultdict(list)
    for row_id, key in keys.items():
        groups[key].append(row_id)
    return [
        ", ".join(f"{names[row_id]} (id {row_id})" for row_id in sorted(ids)) for ids in groups.values() if len(ids) > 1
    ]


def _fill(bind, table: str, keys: dict[int, str]) -> None:
    op.add_column(table, sa.Column("username_key", sa.String(), nullable=True))
    statement = sa.text(f"UPDATE {table} SET username_key = :key WHERE id = :id")
    if keys:
        bind.execute(statement, [{"id": row_id, "key": key} for row_id, key in keys.items()])
    op.alter_column(table, "username_key", nullable=False)


def upgrade() -> None:
    bind = op.get_bind()
    keys = {table: _keys(bind, table) for table in _TABLES}
    if clashes := _clashes(bind, keys["users"]):
        listed = "; ".join(clashes)
        raise RuntimeError(
            f"accounts whose usernames count as the same name: {listed}; "
            "rename one of each group in the admin panel and run the upgrade again"
        )
    for table in _TABLES:
        _fill(bind, table, keys[table])
    op.create_index("ix_users_username_key", "users", ["username_key"], unique=True)
    op.create_index("ix_released_usernames_username_key", "released_usernames", ["username_key"])


def downgrade() -> None:
    op.drop_index("ix_released_usernames_username_key", table_name="released_usernames")
    op.drop_index("ix_users_username_key", table_name="users")
    for table in _TABLES:
        op.drop_column(table, "username_key")
