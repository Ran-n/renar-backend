#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:20:54.161496
Revised: 2026/12/14 18:26:04.925843

Streaming services for the watch place picker (item 66).
"""

import logging

from fastapi import APIRouter, Depends, HTTPException, status
from sqlalchemy.orm import Session

from ..database import get_db
from ..models import StreamingProvider, User
from ..schemas import StreamingProviderOut
from ..tmdb import watch_providers
from ..users.auth import get_current_user

router = APIRouter(prefix="/streaming", tags=["streaming"])
_log = logging.getLogger(__name__)


@router.get("/providers", response_model=list[StreamingProviderOut])
def list_providers(db: Session = Depends(get_db), user: User = Depends(get_current_user)):
    """The streaming services the catalog lists, in the catalog's display priority. When the catalog is down, the
    services already stored from earlier watches, by name; with none stored, 502."""
    try:
        providers = watch_providers.all_providers()
    except HTTPException as exc:
        stored = db.query(StreamingProvider).order_by(StreamingProvider.name).all()
        if not stored:
            raise HTTPException(
                status_code=status.HTTP_502_BAD_GATEWAY, detail="Streaming services are unavailable right now"
            ) from exc
        _log.warning("streaming services served from the stored copy: TMDB unavailable: %s", exc.detail)
        return [
            StreamingProviderOut(id=p.id, name=p.name, logo_url=watch_providers.logo_url(p.logo_path)) for p in stored
        ]
    return [
        StreamingProviderOut(id=p.id, name=p.name, logo_url=watch_providers.logo_url(p.logo_path)) for p in providers
    ]
