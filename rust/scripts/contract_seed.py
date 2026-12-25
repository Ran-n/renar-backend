#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:56.750381
Revised: 2026/12/25 14:42:39.698946

The made-up accounts of contract/seed.sql: every hash, key and sealed secret is made by the Python server's code.
"""

import json
import os
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

import bcrypt
from contract_cases import PASSWORD
from throwaway import python_env

# The authenticator secret of the seed's accounts, and the key that seals it: made up, used nowhere else.
AUTHENTICATOR = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP"
SEALING_KEY = bytes(range(32))
_RECOVERY_CODES = ("abcd-efgh-jkmn", "bcde-fghj-kmnp", "cdef-ghjk-mnpq")
_CODE_ACCOUNT_ID = 9
_QUICK_COST = 4


@dataclass
class _Account:
    id: int
    name: str
    columns: dict[str, str] = field(default_factory=dict)


_LONG_AGO = "'2026-01-02 03:04:05+00'"
_CONFIRMED = {"created_at": _LONG_AGO, "email_confirmed": "true"}
_FULL = {
    **_CONFIRMED,
    "created_at": "'2026-02-03 04:05:06.5+00'",
    "premium_until": "'2999-01-01 00:00:00.123456+00'",
    "pending_email": "'seed_next@example.com'",
    "verified": "true",
    "tester_since": _LONG_AGO,
    "ring_color": "'#E5484D'",
    "home_season_color": "'#000000'",
    "status_colors": """'{"watching": "#112233", "dropped": "#445566", "a": "é"}'""",
    "countdown_colors": "'{}'",
    "language": "'gl'",
    "theme": "'nord'",
    "avatar_id": "1",
    "background_id": "2",
}
_ACCOUNTS = [
    _Account(1, "seed_plain", _CONFIRMED),
    _Account(2, "seed_full", _FULL),
    _Account(3, "seed_long", _CONFIRMED),
    _Account(4, "seed_banned", {**_CONFIRMED, "banned": "true"}),
    _Account(5, "seed_fresh", {"created_at": "now() - interval '2 days 1 hour'"}),
    _Account(6, "seed_late", {"created_at": "now() - interval '7 days 1 hour'"}),
    _Account(7, "seed_leaving", {**_CONFIRMED, "deletion_requested_at": "now() - interval '1 day'"}),
    _Account(8, "seed_gone", _CONFIRMED),
    _Account(_CODE_ACCOUNT_ID, "seed_code", _CONFIRMED),
    _Account(10, "seed_role", _CONFIRMED),
    _Account(11, "seed_broken", _CONFIRMED),
]


def _quoted(text: str) -> str:
    return "'" + text.replace("'", "''") + "'"


def _hash(account: _Account) -> str:
    """One hash at the server's own cost, one that isn't a hash, the rest at the cheapest."""
    if account.name == "seed_broken":
        return "not a hash"
    salt = bcrypt.gensalt() if account.name == "seed_long" else bcrypt.gensalt(_QUICK_COST)
    return bcrypt.hashpw(PASSWORD.encode(), salt).decode()


def _insert(account: _Account) -> str:
    from renar_backend.users.username_key import username_key

    columns = {
        "id": str(account.id),
        "username": _quoted(account.name),
        "username_key": _quoted(username_key(account.name)),
        "email": _quoted(f"{account.name}@example.com"),
        "password_hash": _quoted(_hash(account)),
        **account.columns,
    }
    return f"INSERT INTO users ({', '.join(columns)}) VALUES ({', '.join(columns.values())});"


def _images() -> list[str]:
    row = "INSERT INTO images (id, hash, size_bytes, created_at) VALUES ({id}, '{hash}', 1, now());"
    return [row.format(id=number, hash=f"seeded-picture-{number}") for number in (1, 2)]


def _authenticator() -> list[str]:
    from renar_backend.users import admin_crypto, recovery_codes

    sealed = admin_crypto.encrypt(SEALING_KEY, _CODE_ACCOUNT_ID, AUTHENTICATOR).hex()
    codes = [recovery_codes._hash(code) for code in _RECOVERY_CODES]
    return [
        "INSERT INTO user_authenticators (user_id, secret_enc, version)"
        f" VALUES ({_CODE_ACCOUNT_ID}, '\\x{sealed}', 3);",
        *(
            f"INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES ({_CODE_ACCOUNT_ID}, '{code}');"
            for code in codes
        ),
        "INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (10, 'moderator', now());",
        "INSERT INTO review_whitelist (user_id, created_at) VALUES (2, now());",
    ]


def statements() -> str:
    """The seed's SQL."""
    with tempfile.TemporaryDirectory() as folder:
        # The modules read their settings when they are imported; no database is reached.
        os.environ.update(python_env("postgresql+psycopg://nobody@127.0.0.1:1/none", Path(folder)))
        lines = [*_images(), *map(_insert, _ACCOUNTS), *_authenticator()]
    return "\n".join([*lines, "SELECT setval('users_id_seq', 100);"]) + "\n"


# The seed's shape, checked where it is written: PostgreSQL would refuse a broken colour map only on insert.
for _column in ("status_colors", "countdown_colors"):
    json.loads(_FULL[_column].strip("'"))
