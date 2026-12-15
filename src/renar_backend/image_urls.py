#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.006427
Revised: 2026/12/14 04:44:39.030965

The public URLs of pictures (item 85): every poster, backdrop, still, person
photo, edition cover and alternate artwork is a URL on this backend under
``/images/``, so no answer names the catalog a picture came from. Kept free of
imports from the rest of the package so models and schemas can both use it.
"""

import base64
import re

# The image sizes the API hands out (item 85). A client that asks for another
# size gets a 404, as TMDB does for an unknown one.
POSTER_SIZE = "w342"
BACKDROP_SIZE = "w780"
STILL_SIZE = "w300"
PERSON_SIZE = "w185"


def title_image_url(title_id: int, kind: str = "poster", size: str = POSTER_SIZE) -> str:
    """The URL of a title's poster or backdrop on this backend."""
    return f"/images/titles/{title_id}/{kind}?size={size}"


def still_image_url(title_id: int, season: int, episode: int, *, size: str = STILL_SIZE) -> str:
    """The URL of one episode's still."""
    return f"/images/titles/{title_id}/seasons/{season}/episodes/{episode}/still?size={size}"


def person_image_url(person_id: int, size: str = PERSON_SIZE) -> str:
    """The URL of a person's photo."""
    return f"/images/people/{person_id}?size={size}"


def edition_image_url(edition_id: int, size: str = POSTER_SIZE) -> str:
    """The URL of an edition's cover."""
    return f"/images/editions/{edition_id}?size={size}"


def cover_image_url(cover_id: int, size: str = POSTER_SIZE) -> str:
    """The URL of an Open Library cover by its cover id (a search result or a work has no edition id)."""
    return f"/images/covers/{cover_id}?size={size}"


def artwork_image_url(artwork_id: str, size: str = POSTER_SIZE) -> str:
    """The URL of an alternate poster, backdrop or still picked from the catalog."""
    return f"/images/artwork/{artwork_id}?size={size}"


# An artwork id is the picture's catalog path (for example "/abc.jpg") in
# URL-safe base64 without padding. Decoding checks the shape; the route checks
# the size.
_ARTWORK_PATH = re.compile(r"/[\w-]{1,200}\.(?:jpg|jpeg|png|webp)", re.ASCII)


def artwork_id_for(path: str) -> str | None:
    """The artwork id of a catalog picture path, None when the path isn't one."""
    if _ARTWORK_PATH.fullmatch(path) is None:
        return None
    return base64.urlsafe_b64encode(path.encode("ascii")).rstrip(b"=").decode("ascii")


def artwork_path_of(artwork_id: str) -> str | None:
    """The catalog picture path an artwork id names, None for anything else."""
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,300}", artwork_id):
        return None
    try:
        path = base64.urlsafe_b64decode(artwork_id + "=" * (-len(artwork_id) % 4)).decode("ascii")
    except (ValueError, UnicodeDecodeError):
        return None
    return path if _ARTWORK_PATH.fullmatch(path) else None


# A TMDB picture as Renar stores its URL: group 1 is TMDB's file path ("/abc.jpg").
TMDB_STORED_PICTURE = re.compile(r"https://image\.tmdb\.org/t/p/[\w]+(/[\w-]{1,200}\.(?:jpg|jpeg|png|webp))", re.ASCII)


def artwork_id_of_source(source_url: str | None) -> str | None:
    """The artwork id of a catalog picture's stored source URL (a TMDB image
    URL the picker picked it from), None for any other source."""
    match = TMDB_STORED_PICTURE.fullmatch(source_url or "")
    return artwork_id_for(match.group(1)) if match else None
