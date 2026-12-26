#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.756149
Revised: 2026/12/26 01:09:50.869554

Changing the site settings: what may be stored (each field's bounds, which
the admin page's min/max come from too, and the checks beyond them), and the
save. The lowest values keep the server usable: with one request a minute, or a
ban at the first unknown path, nobody could open the panel to undo it. They
apply to a value being changed; one stored below its minimum (an older save, or
the .env the row was made from) stays valid until somebody changes it.

The admin Site Settings page (routers/admin/settings.py) and the
``site-setting`` command (site_cli.py) both save through ``save``, so the two
can't drift.

``save`` returns the changes; the caller writes one audit line per change,
naming who made it.
"""

import ipaddress
import json
import re
from dataclasses import dataclass, field
from typing import Annotated

import blake3
from pydantic import AfterValidator, BaseModel, BeforeValidator, Field
from sqlalchemy.orm import Session

from . import site_settings
from .constants import EMAIL_RE
from .models import SiteSettings, User
from .refusal import ActionRefused
from .schemas import SafeStr

# field -> (lowest, highest) accepted value
BOUNDS = {
    "rate_limit_per_minute": (60, 100_000),
    "flood_ban_per_minute": (120, 100_000),
    "auth_rate_limit_per_minute": (5, 10_000),
    "register_per_hour_per_ip": (1, 10_000),
    "username_check_per_minute": (1, 10_000),
    "login_backoff_threshold": (3, 1000),
    "login_backoff_account_threshold": (5, 10_000),
    "login_backoff_minutes": (1, 10_080),
    "probe_ban_threshold": (5, 1000),
    "probe_window_minutes": (1, 1440),
    "ban_minutes": (1, 1440),
    "strike_ban_threshold": (3, 100),
    "tmdb_db_cache_hours": (1, 8760),
    "confirmation_code_ttl_minutes": (1, 1440),
    "email_confirmation_grace_days": (1, 365),
    "unconfirmed_account_cleanup_days": (1, 365),
    "username_cooldown_days": (0, 365),
    "deletion_grace_days": (1, 365),
}
_LOWEST_STORED = 1  # the minimum until 0.32.1, so a stored value may be this low
SENDER_NAME_MAX = 100
SENDER_ADDRESS_MAX = 200
STALE = "The settings changed after this page was loaded. Reload it to see them, then make your change again."
# The two settings stored as lists and typed as one comma-separated text.
TAG_FIELDS = ("turnstile_dev_hostnames", "exempt_ips")


def _bounded(name: str):
    low, high = BOUNDS[name]
    return Field(ge=min(low, _LOWEST_STORED), le=high)  # the minimum itself: _check_limits


def tags(value: str) -> list[str]:
    """A tag input's comma-separated value."""
    return [part.strip() for part in value.split(",") if part.strip()]


def _email(value: str) -> str:
    if not EMAIL_RE.match(value):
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
    username_check_per_minute: int = _bounded("username_check_per_minute")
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


def stored_form(ss: SiteSettings) -> dict[str, object]:
    """The stored settings as the form would submit them (the tag fields as
    one comma-separated text)."""
    values = {name: getattr(ss, name) for name in SiteSettingsForm.model_fields}
    for name in TAG_FIELDS:
        values[name] = ", ".join(values[name])
    return values


def fingerprint(ss: SiteSettings) -> str:
    """Identifies the stored settings: what a form was filled from is what a save may replace."""
    return blake3.blake3(json.dumps(stored_form(ss), sort_keys=True).encode()).hexdigest()


def _check_limits(form: SiteSettingsForm, ss: SiteSettings) -> None:
    """Refuse a changed limit below its minimum, and a flood ban not above the soft limit: it would
    ban whoever the soft limit should only slow down."""
    for name, (low, _high) in BOUNDS.items():
        if getattr(form, name) < low and getattr(form, name) != getattr(ss, name):
            raise ActionRefused(422, f"{name}: the lowest value is {low}")
    soft, flood = form.rate_limit_per_minute, form.flood_ban_per_minute
    if flood <= soft and (soft, flood) != (ss.rate_limit_per_minute, ss.flood_ban_per_minute):
        raise ActionRefused(422, f"flood_ban_per_minute ({flood}) must be above rate_limit_per_minute ({soft})")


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
                raise ActionRefused(422, f"Exempt IPs: {entry!r} isn't an IP address") from exc
        kept.append(entry)
    return kept


_HOST_NAME = re.compile(
    r"^(?=.{1,253}$)[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$"
)


def checked_hostnames(submitted: list[str], stored: list[str]) -> list[str]:
    """The Turnstile dev hostnames to store: each new entry a bare host name, the form a request's
    Host header reaches the check in (a port or a path would never match, so it is refused).
    Entries already stored stay as they are, as checked_ips keeps them."""
    for entry in submitted:
        if entry not in stored and not _HOST_NAME.match(entry):
            raise ActionRefused(422, f"Turnstile dev hostnames: {entry!r} isn't a host name")
    return submitted


@dataclass
class Saved:
    """What a save changed: (setting, old, new) per change, and how many
    accounts turning e-mail confirmation off confirmed."""

    changes: list[tuple[str, object, object]] = field(default_factory=list)
    confirmed: int = 0


def _confirm_all_accounts(db: Session) -> int:
    """Turning e-mail confirmation off means the concept stops mattering
    entirely, not that whoever hadn't confirmed yet stays silently excluded
    from /stats/ranking or blocked at login forever (see the field's docstring
    in models.py). Fires the trigger per row (a bulk UPDATE is still row-level
    at the Postgres level), so app_counters.total_users comes out correct
    without a separate resync step."""
    return (
        db.query(User)
        .filter(User.email_confirmed.is_(False))
        .update({User.email_confirmed: True, User.email_confirmation_bypassed: True}, synchronize_session=False)
    )


def save(db: Session, form: SiteSettingsForm, loaded: str) -> Saved:
    """Store the form's values that differ, commit, and drop this process's
    cached copy (another process re-reads within site_settings' TTL).
    ``loaded`` is the ``fingerprint`` of the settings the form was filled from:
    refused (409) when they changed since, because the form holds every
    setting and would put the old values back."""
    site_settings.get_site_settings(db)  # makes the row if it doesn't exist yet
    # Lock the row for the whole read-compare-write (and reread it, not the copy this
    # session may already hold): two admins saving at once must not lose one another's values.
    ss = db.get(SiteSettings, 1, with_for_update=True, populate_existing=True)
    values = form.model_dump(include=set(SiteSettingsForm.model_fields))
    if loaded != fingerprint(ss):
        if values == stored_form(ss):  # the same save sent twice
            return Saved()
        raise ActionRefused(409, STALE)
    _check_limits(form, ss)
    values["turnstile_dev_hostnames"] = checked_hostnames(
        tags(form.turnstile_dev_hostnames), ss.turnstile_dev_hostnames
    )
    values["exempt_ips"] = checked_ips(tags(form.exempt_ips), ss.exempt_ips)
    saved = Saved()
    if ss.email_confirmation_enabled and not form.email_confirmation_enabled:
        saved.confirmed = _confirm_all_accounts(db)
    for name, new in values.items():
        old = getattr(ss, name)
        if old != new:
            setattr(ss, name, new)
            saved.changes.append((name, old, new))
    db.commit()
    site_settings.invalidate()
    return saved
