#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:20:54.161496
Revised: 2026/12/20 22:42:32.789274

Streaming services for the watch place picker (item 66).
"""

import logging
from typing import Annotated

from fastapi import APIRouter, Depends, HTTPException, Query, Response
from pydantic import StringConstraints
from sqlalchemy.orm import Session

from ..database import get_db
from ..models import StreamingProvider, User
from ..schemas import StreamingProviderOut
from ..tmdb import watch_providers
from ..tmdb.own_services import OWN_SERVICES, own_mark
from ..users.auth import get_current_user

router = APIRouter(prefix="/streaming", tags=["streaming"])
_log = logging.getLogger(__name__)

CountryCode = Annotated[str, StringConstraints(pattern=r"^[A-Z]{2}$")]
MAX_COUNTRIES = 10
# set when the catalog was down and the answer is the stored copy: the app then asks again, rather than keeping it
PARTIAL_HEADER = "X-Catalog-Partial"


def _answer(services: list[watch_providers.Provider] | list[StreamingProvider]) -> list[StreamingProviderOut]:
    """The services as the app reads them, then the other platforms (a disc, Jellyfin…) not already among them."""
    rows = [
        StreamingProviderOut(
            id=p.id, name=p.name, logo_url=watch_providers.logo_url(p.logo_path), own=own_mark(p.id, p.name)
        )
        for p in services
    ]
    listed = {p.id for p in services}
    return rows + [
        StreamingProviderOut(id=own.id, name=own.name, logo_url=None, own=own.mark)
        for own in OWN_SERVICES
        if own.id not in listed
    ]


@router.get("/providers", response_model=list[StreamingProviderOut])
def list_providers(
    response: Response,
    country: Annotated[list[CountryCode] | None, Query(max_length=MAX_COUNTRIES)] = None,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The streaming services the catalog lists, in the catalog's display priority; with `country` (repeatable, two
    capital letters) the ones offered there come first. The countries are only used for this answer, never stored.
    When the catalog is down, the services already stored from earlier watches, by name, and the other platforms:
    a disc or Jellyfin never depends on the catalog; that answer carries `X-Catalog-Partial: 1`."""
    try:
        providers = watch_providers.in_countries(watch_providers.all_providers(), country or ())
    except HTTPException as exc:
        stored = db.query(StreamingProvider).order_by(StreamingProvider.name).all()
        _log.warning("streaming services served from the stored copy: TMDB unavailable: %s", exc.detail)
        response.headers[PARTIAL_HEADER] = "1"
        return _answer(stored)
    return _answer(providers)
