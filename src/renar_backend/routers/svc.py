#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/12 17:00:30.032438
Revised: 2026/12/14 03:35:48.494382

Machine-to-machine endpoints so the renar-frontend web server's own
anti-abuse guard (renar-frontend/src/renar_frontend/anti_abuse.py) can
share this server's persisted ban state instead of keeping its own: an IP
permabanned or struck on either surface is blocked on both, and a frontend
restart reloads both permabans and active temp bans instead of granting
amnesty. Guarded by INTERNAL_SERVICE_SECRET, not the admin session — there is
no browser involved. Deliberately NOT under /internal/, which is honeypot
bait (see security.HONEYPOT_PREFIXES) that permabans real callers.

GET /bans is also the frontend's steady-state path: past startup, it
re-pulls this on a long interval (default 60 minutes — permabans never
expire, so lag doesn't cost anything) instead of asking about individual
IPs, keeping this frontend-initiated and the backend still unaware the
frontend exists.
"""

import ipaddress
import logging
import threading
import time
from collections import defaultdict, deque

from fastapi import APIRouter, Depends, Header, HTTPException, Request
from pydantic import BaseModel, field_validator
from sqlalchemy.orm import Session

from .. import site_settings
from ..config import settings
from ..database import get_db
from ..models import BannedIP
from ..schemas import BansOut, SafeStr, StrikeResultOut, SvcStatusOut
from ..users.admin_session import same_secret
from ..users.security import client_ip, load_active_temp_bans, note_temp_ban, permaban, strike_and_maybe_ban

router = APIRouter(prefix="/svc", tags=["svc"])
_log = logging.getLogger(__name__)

# A wrong-secret caller here is either a stale internal deployment (annoying
# but harmless) or someone guessing the secret (not harmless) — the 404
# posture below hides which, and unlike a real unknown-path probe this route
# always resolves, so AbuseGuardMiddleware's own probe-scanner ban never
# sees it. Track failures ourselves so repeated guessing still escalates
# through the same strike/ban path a probing scanner would hit. Exempt IPs
# (127.0.0.1/::1 by default — see site_settings) skip this entirely: the
# frontend itself calls from localhost, and a misconfigured/stale local
# deployment retrying with a wrong secret must never end up banning the
# machine it's running on.
_MINUTE = 60.0
_FAIL_LIMIT_PER_MINUTE = 5
_auth_failures: dict[str, deque[float]] = defaultdict(deque)
# The secret check is a sync dependency, so it runs on the thread pool.
_auth_failures_lock = threading.Lock()


# Above this many tracked callers, the ones with nothing left in the window
# are forgotten, so rotating source addresses can't grow the dict forever.
_MAX_TRACKED_CALLERS = 10_000


def _forget_idle_callers(now: float) -> None:
    if len(_auth_failures) <= _MAX_TRACKED_CALLERS:
        return
    for ip in [ip for ip, failures in list(_auth_failures.items()) if not failures or failures[-1] < now - _MINUTE]:
        _auth_failures.pop(ip, None)


def _strike(ip: str, reason: str) -> tuple[int, float | None]:
    """Record an offence and enforce what it earned: a permaban, or a temp
    ban the running guard picks up on its next request."""
    count, until = strike_and_maybe_ban(ip, reason)
    if until is None:
        permaban(ip, f"{count} repeated offenses: {reason}")
    else:
        note_temp_ban(ip, until)
    return count, until


def _note_auth_failure(ip: str) -> None:
    if ip in site_settings.current().exempt_ips:
        return
    now = time.time()
    with _auth_failures_lock:
        _forget_idle_callers(now)
        failures = _auth_failures[ip]
        while failures and failures[0] < now - _MINUTE:
            failures.popleft()
        failures.append(now)
        over_limit = len(failures) > _FAIL_LIMIT_PER_MINUTE
    if over_limit:
        _strike(ip, f"repeated invalid /svc auth: >{_FAIL_LIMIT_PER_MINUTE}/min")


def _require_internal_secret(request: Request, x_internal_secret: str | None = Header(default=None)) -> None:
    # 404 rather than 401/403: an unconfigured or wrong-secret caller should
    # see no evidence this route exists, matching the honeypot posture below.
    expected = settings.internal_service_secret
    if expected and same_secret(x_internal_secret or "", expected):
        return
    ip = client_ip(request)
    _log.warning(
        "svc auth rejected for %s: header_present=%s configured=%s", ip, x_internal_secret is not None, bool(expected)
    )
    _note_auth_failure(ip)
    raise HTTPException(status_code=404)


class _IpRequest(BaseModel):
    ip: SafeStr
    reason: SafeStr

    @field_validator("ip")
    @classmethod
    def _real_address(cls, value: str) -> str:
        """Only an IPv4/IPv6 address is ever banned, in its canonical form,
        so a typo or a hostname can't land in the ban list."""
        try:
            return str(ipaddress.ip_address(value.strip()))
        except ValueError:
            raise ValueError("ip must be an IPv4 or IPv6 address") from None


class BanRequest(_IpRequest):
    pass


class StrikeRequest(_IpRequest):
    pass


# Deliberately unpaged: the frontend preloads the whole permaban set at its start (renar-frontend
# anti_abuse.py, GET /svc/bans). A page would silently leave the rest unbanned after a restart.
# Paging needs a coordinated change: a "more" signal here and a loop there.
@router.get("/bans", dependencies=[Depends(_require_internal_secret)], response_model=BansOut)
def list_banned_ips(db: Session = Depends(get_db)):
    return {
        "ips": [ip for (ip,) in db.query(BannedIP.ip).all()],
        "temp_bans": load_active_temp_bans(),
    }


@router.post("/bans", dependencies=[Depends(_require_internal_secret)], response_model=SvcStatusOut)
def add_banned_ip(body: BanRequest):
    permaban(body.ip, body.reason)
    return {"status": "ok"}


@router.post("/strikes", dependencies=[Depends(_require_internal_secret)], response_model=StrikeResultOut)
def add_strike(body: StrikeRequest):
    """For non-honeypot bans (floods) — goes through the same persisted,
    escalating strike/temp-ban logic used for this server's own offenders,
    rather than a flat one-off ban, so a repeat scanner hitting only the
    frontend still escalates toward a permaban over time."""
    _, until = _strike(body.ip, body.reason)
    if until is None:
        return {"permanent": True, "banned_until": None}
    return {"permanent": False, "banned_until": until}
