#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:06.993381
Revised: 2026/11/25 09:29:31.082454

What the Site Settings form may submit: each field's bounds (the page's
min/max come from the same table) and the checks beyond them, plus writing
the accepted values with one audit line per change.
"""

import ipaddress
import logging
from typing import Annotated

from fastapi import HTTPException
from pydantic import AfterValidator, BaseModel, BeforeValidator, Field

from ...models import SiteSettings
from ...schemas import SafeStr
from ._html import _EMAIL_RE

_log = logging.getLogger(__name__)

# field -> (lowest, highest) accepted value
BOUNDS = {
    "rate_limit_per_minute": (1, 100_000),
    "flood_ban_per_minute": (1, 100_000),
    "auth_rate_limit_per_minute": (1, 10_000),
    "register_per_hour_per_ip": (1, 10_000),
    "login_backoff_threshold": (1, 1000),
    "login_backoff_account_threshold": (1, 10_000),
    "login_backoff_minutes": (1, 10_080),
    "probe_ban_threshold": (1, 1000),
    "probe_window_minutes": (1, 1440),
    "ban_minutes": (1, 1440),
    "strike_ban_threshold": (1, 100),
    "tmdb_db_cache_hours": (1, 8760),
    "confirmation_code_ttl_minutes": (1, 1440),
    "email_confirmation_grace_days": (1, 365),
    "unconfirmed_account_cleanup_days": (1, 365),
    "username_cooldown_days": (0, 365),
    "deletion_grace_days": (1, 365),
}
SENDER_NAME_MAX = 100
SENDER_ADDRESS_MAX = 200


def _bounded(name: str):
    low, high = BOUNDS[name]
    return Field(ge=low, le=high)


def tags(value: str) -> list[str]:
    """A tag input's comma-separated value."""
    return [part.strip() for part in value.split(",") if part.strip()]


def _email(value: str) -> str:
    if not _EMAIL_RE.match(value):
        raise ValueError("not an e-mail address")
    return value


_Text = Annotated[SafeStr, BeforeValidator(str.strip)]


class SiteSettingsForm(BaseModel):
    """Every field is the SiteSettings column of the same name. An unchecked
    checkbox isn't submitted at all, hence the False defaults. The two tag
    inputs arrive as one comma-separated text each (see ``tags``)."""

    registration_open: bool = False
    invite_only: bool = False
    turnstile_enabled: bool = False
    turnstile_dev_hostnames: SafeStr = ""
    email_confirmation_enabled: bool = False
    rate_limit_per_minute: int = _bounded("rate_limit_per_minute")
    flood_ban_per_minute: int = _bounded("flood_ban_per_minute")
    auth_rate_limit_per_minute: int = _bounded("auth_rate_limit_per_minute")
    register_per_hour_per_ip: int = _bounded("register_per_hour_per_ip")
    login_backoff_threshold: int = _bounded("login_backoff_threshold")
    login_backoff_account_threshold: int = _bounded("login_backoff_account_threshold")
    login_backoff_minutes: int = _bounded("login_backoff_minutes")
    probe_ban_threshold: int = _bounded("probe_ban_threshold")
    probe_window_minutes: int = _bounded("probe_window_minutes")
    ban_minutes: int = _bounded("ban_minutes")
    strike_ban_threshold: int = _bounded("strike_ban_threshold")
    trust_proxy_headers: bool = False
    exempt_ips: SafeStr = ""
    tmdb_db_cache_hours: int = _bounded("tmdb_db_cache_hours")
    email_sender_name: _Text = Field(min_length=1, max_length=SENDER_NAME_MAX)
    email_sender_address: Annotated[_Text, AfterValidator(_email)] = Field(max_length=SENDER_ADDRESS_MAX)
    confirmation_code_ttl_minutes: int = _bounded("confirmation_code_ttl_minutes")
    email_confirmation_grace_days: int = _bounded("email_confirmation_grace_days")
    unconfirmed_account_cleanup_days: int = _bounded("unconfirmed_account_cleanup_days")
    username_cooldown_days: int = _bounded("username_cooldown_days")
    deletion_grace_days: int = _bounded("deletion_grace_days")


def checked_ips(submitted: list[str], stored: list[str]) -> list[str]:
    """The exempt IPs to store: new entries must be IP addresses and are
    written in their canonical form, the one client IPs are compared in.
    Entries already stored stay as they are, so an old unusual value never
    blocks saving the rest of the page."""
    kept = []
    for entry in submitted:
        if entry not in stored:
            try:
                entry = str(ipaddress.ip_address(entry))
            except ValueError as exc:
                raise HTTPException(status_code=422, detail=f"Exempt IPs: {entry!r} isn't an IP address") from exc
        kept.append(entry)
    return kept


def apply_changes(ss: SiteSettings, values: dict, admin_user: str) -> None:
    """Write the values that differ, one audit line each."""
    for name, new in values.items():
        old = getattr(ss, name)
        if old != new:
            setattr(ss, name, new)
            _log.info("admin=%s changed site setting %s: %r -> %r", admin_user, name, old, new)
