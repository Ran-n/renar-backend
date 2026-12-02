#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 00:46:39.711204
Revised: 2026/11/30 00:50:19.993325

Service health, status, ban list and app release schemas.
"""

from datetime import datetime

from pydantic import BaseModel

# ---------- svc ----------


class BansOut(BaseModel):
    """Shape returned by GET /svc/bans.

    ``ips`` is the list of permanently banned IPs; ``temp_bans`` maps each
    active temp-banned IP to its Unix-timestamp expiry (float)."""

    ips: list[str]
    temp_bans: dict[str, float]


class SvcStatusOut(BaseModel):
    """Simple acknowledgement returned by POST /svc/bans."""

    status: str


class StrikeResultOut(BaseModel):
    """Shape returned by POST /svc/strikes."""

    permanent: bool
    banned_until: float | None = None


class AppReleaseOut(BaseModel):
    """One APK the in-app updater can install (see app_releases.py)."""

    id: int
    platform: str
    version: str
    size_bytes: int
    sha256: str
    blake3: str
    notes: str | None
    signature: str | None
    uploaded_at: datetime
    download_url: str


# ---------- service ----------


class HealthOut(BaseModel):
    """Shape returned by GET /health (liveness probe): always "ok"."""

    status: str


class RootOut(HealthOut):
    """Shape returned by GET /: lets a browser confirm the server address,
    plus the running backend version."""

    message: str
    version: str
