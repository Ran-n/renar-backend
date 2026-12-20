#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/20 17:56:46.279596
Revised: 2026/12/20 17:56:46.279596

The platforms of the watch place picker that are no streaming service of the catalog: a TV channel, a disc, a file,
a pirated copy, and the media servers people run themselves. They are rows of `streaming_providers` like the others,
so a watch names them the same way. TMDB doesn't list them (Plex aside), so their ids are ours: far above TMDB's
(a few thousand), never reused, and the app knows them by `mark`, not by id.
"""

from dataclasses import dataclass

PLEX_MARK = "plex"


@dataclass(frozen=True)
class OwnService:
    id: int
    name: str
    mark: str


# Ids 1000002, 1000003 and 1000008 are also written by migration 4b7d1c92e6a0.
OWN_SERVICES = (
    OwnService(1_000_001, "TV channel", "broadcast"),
    OwnService(1_000_002, "Disc", "disc"),
    OwnService(1_000_003, "File", "file"),
    OwnService(1_000_004, "Pirated", "pirated"),
    OwnService(1_000_005, "Jellyfin", "jellyfin"),
    OwnService(1_000_006, "Emby", "emby"),
    OwnService(1_000_007, "Kodi", "kodi"),
    OwnService(1_000_008, "Other", "other"),
)


def own_service(provider_id: int) -> OwnService | None:
    return next((service for service in OWN_SERVICES if service.id == provider_id), None)


def own_mark(provider_id: int, name: str) -> str | None:
    """Which of these a service is, None for a streaming one. Plex keeps the catalog's row: it is TMDB's one entry
    for both the server and its channels, and watches already name it."""
    service = own_service(provider_id)
    if service is not None:
        return service.mark
    return PLEX_MARK if name.casefold() == PLEX_MARK else None
