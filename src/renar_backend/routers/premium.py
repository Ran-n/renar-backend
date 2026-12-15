#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:25:42.427427
Revised: 2026/12/15 02:34:03.267651

Premium account features: the color palette, the profile style (avatar ring
+ username colors) and the verified-badge request flow.

Everything that *writes* premium state is gated by require_premium — the
frontend's locked controls are cosmetic, this is the enforcement — except
withdrawing a verification request, which an account can still do after its
premium lapsed.
"""

import logging

from fastapi import APIRouter, Depends, HTTPException, status
from sqlalchemy.orm import Session

from ..database import get_db
from ..events import publish as publish_event
from ..models import User
from ..schemas import PaletteOut, PremiumStyleUpdate, UserOut
from ..users.auth import get_current_user, require_premium
from ..users.premium import PALETTE, feature_enabled

router = APIRouter(prefix="/premium", tags=["premium"])
_log = logging.getLogger(__name__)


@router.get("/palette", response_model=PaletteOut)
def palette(user: User = Depends(get_current_user)):
    """Server-defined color options — the single source the pickers render."""
    return {"colors": list(PALETTE)}


# Color dicts patched one key at a time.
_PER_KEY_COLORS = ("status_colors", "countdown_colors")


def _merged_colors(stored: dict[str, str] | None, patch: dict[str, str | None] | None) -> dict[str, str] | None:
    """A null patch clears every override; inside it, a null color clears
    that key and the others keep their value."""
    if patch is None:
        return None
    merged = {**(stored or {}), **patch}
    return {key: color for key, color in merged.items() if color is not None} or None


@router.patch("/style", response_model=UserOut)
def update_style(
    data: PremiumStyleUpdate,
    db: Session = Depends(get_db),
    user: User = Depends(require_premium),
):
    if not feature_enabled("style"):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Profile style is currently disabled")
    changes = data.model_dump(exclude_unset=True)  # explicit null clears a color
    for field, value in changes.items():
        if field in _PER_KEY_COLORS:
            value = _merged_colors(getattr(user, field), value)
        setattr(user, field, value)
    db.commit()
    db.refresh(user)
    _log.info("user id=%s updated premium style %s", user.id, changes)
    if changes:
        publish_event(user.id, "settings_changed")
    return user


@router.post("/verification-request", response_model=UserOut)
def request_verification(
    db: Session = Depends(get_db),
    user: User = Depends(require_premium),
):
    if not feature_enabled("verification"):
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN, detail="Verification requests are currently disabled"
        )
    if user.verified:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Already verified")
    user.verification_requested = True
    db.commit()
    db.refresh(user)
    _log.info("user id=%s requested verification", user.id)
    return user


@router.delete("/verification-request", response_model=UserOut)
def withdraw_verification_request(
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    # withdrawing must work even after premium lapses — no gate
    user.verification_requested = False
    db.commit()
    db.refresh(user)
    _log.info("user id=%s withdrew verification request", user.id)
    return user
