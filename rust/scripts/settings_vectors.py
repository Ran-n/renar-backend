#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:56.971046
Revised: 2026/12/25 14:35:56.971046

The settings part of vectors.py: what the Python server makes of an environment, or which names it refuses.
"""

import os

from pydantic import ValidationError
from pydantic_settings import SettingsError

_TRIED: list[dict[str, str]] = [
    {},
    {"SECRET_KEY": "", "ADMIN_PATH": "/panel/", "PROD_TURNSTILE_SITE_KEY": " a "},
    *({"LOG_LEVEL": level} for level in ("debug", " Warning ", "loud", "", "CRITICAL")),
    *(
        {"ACCESS_TOKEN_EXPIRE_MINUTES": number}
        for number in (
            "5", " 5 ", "+5", "-5", "5.0", "5.5", "1_000", "", "x", "0x10", "1e3", "٣", "99999999999", "05", "5.",
        )
    ),
    *({"DB_STATEMENT_TIMEOUT_S": number} for number in ("1", "0", "-1")),
    {"DB_IDLE_TRANSACTION_TIMEOUT_S": "0"},
    *(
        {"ENABLE_DOCS": flag}
        for flag in (
            "true", "TRUE", "1", "yes", "on", "t", "Y", "false", "0", "no", "off", "f", "n", "", "2", " true", "x",
        )
    ),
    *(
        {"CORS_ORIGINS": origins}
        for origins in (
            '["https://a.example.com"]', "[]", "https://a.example.com", "", "null", '{"a": 1}', "[1]", '"a"',
        )
    ),
    {"EXEMPT_IPS": ' ["192.0.2.1"] ', "TURNSTILE_DEV_HOSTNAMES": '["api.dev.example.com"]'},
    {"UPDATE_FEEDS": "[]"},
    {"UPDATE_FEEDS": '["https://a.example.com"]', "UPDATE_RELEASE_URL": "x"},
    {"CF_ACCESS_TEAM_DOMAIN": " https://a.example.com/ ", "CF_ACCESS_AUD": " b "},
    {"CF_ACCESS_TEAM_DOMAIN": "http://https://a.example.com//", "CF_ACCESS_AUD": "b"},
    {"CF_ACCESS_TEAM_DOMAIN": "a.example.com"},
    {"CF_ACCESS_TEAM_DOMAIN": "https://", "CF_ACCESS_AUD": ""},
    {"CF_ACCESS_AUD": "b"},
    {"CF_ACCESS_PHONE_CLIENT_ID": "a"},
    {"CF_ACCESS_PHONE_CLIENT_ID": "a", "CF_ACCESS_PHONE_CLIENT_SECRET": "b"},
    {"cors_origins": "[]", "Log_Level": "error"},
    {"DATABASE_URL": ""},
    {"LOGIN_BACKOFF_MINUTES": "x", "BAN_MINUTES": "y"},
]  # fmt: skip


def _refused_fields(error: ValidationError | SettingsError) -> list[str]:
    if isinstance(error, SettingsError):
        return [str(error).split('"')[1]]
    return [str(problem["loc"][0]) if problem["loc"] else "both" for problem in error.errors()]


def _settings_of(given: dict[str, str]) -> dict:
    from renar_backend.config import Settings

    fields = {name.upper() for name in Settings.model_fields}
    kept = {name: value for name, value in os.environ.items() if name.upper() not in fields}
    os.environ.clear()
    os.environ.update({**kept, "DATABASE_URL": "postgresql+psycopg://u@127.0.0.1/d", **given})
    try:
        values = Settings(_env_file=None).model_dump(exclude={"media_dir", "admin_key_file"})
    except (ValidationError, SettingsError) as error:
        return {"env": given, "refused": _refused_fields(error)}
    return {"env": given, "values": values}


def cases() -> list[dict]:
    """Every environment tried, with its values or the names refused."""
    return [_settings_of(given) for given in _TRIED]
