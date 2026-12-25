#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.417905
Revised: 2026/12/25 13:56:21.417905

The files and long values the cases send, built the same way on every run: a small picture, a TV Time export,
a file that is no archive, a stand-in for an app package.

A case names one as `{{png_b64}}` in a body, or as `{"file": {"name": ..., "fixture": "tvtime_zip"}}` in `files`.
Only the standard library is used, so check.py needs nothing the recorder's server has.
"""

import base64
import csv
import io
import struct
import zipfile
import zlib

_PICTURE_SIDE = 96
_ZIP_DATE = (2020, 1, 1, 0, 0, 0)
# (member of the export, its columns, its rows): the tables the importer reads (users/tvtime_export.py).
_TVTIME_TABLES = (
    (
        "gdpr-data/user_tv_show_data.csv",
        ["tv_show_id", "tv_show_name", "is_favorited"],
        [
            {
                "tv_show_id": "7001",
                "tv_show_name": "Larkhollow (fixture series)",
                "is_favorited": "1",
            }
        ],
    ),
    (
        "gdpr-data/followed_tv_show.csv",
        ["tv_show_id", "archived"],
        [{"tv_show_id": "7001", "archived": "0"}],
    ),
    ("gdpr-data/user_show_special_status.csv", ["tv_show_id", "status"], []),
    ("gdpr-data/tv_show_rate.csv", ["tv_show_id", "rating"], []),
    (
        "gdpr-data/tracking-prod-records-v2.csv",
        ["s_id", "s_no", "ep_no", "created_at"],
        [
            {
                "s_id": "7001",
                "s_no": "1",
                "ep_no": "1",
                "created_at": "2019-03-02 21:00:00",
            },
            {
                "s_id": "7001",
                "s_no": "1",
                "ep_no": "2",
                "created_at": "2019-03-09 21:00:00",
            },
        ],
    ),
    (
        "gdpr-data/tracking-prod-records.csv",
        ["movie_name", "type", "runtime", "release_date", "created_at", "uuid"],
        [
            {
                "movie_name": "Winter Meridian",
                "type": "towatch",
                "runtime": "0",
                "release_date": "2011-11-18",
                "created_at": "2019-04-01 10:00:00",
                "uuid": "contract-movie-1",
            }
        ],
    ),
    (
        "gdpr-data/show_comment.csv",
        ["id", "parent_comment_id", "tv_show_id", "comment", "created_at"],
        [],
    ),
    (
        "gdpr-data/episode_comment.csv",
        [
            "id",
            "parent_comment_id",
            "tv_show_name",
            "episode_season_number",
            "episode_number",
            "comment",
            "created_at",
        ],
        [],
    ),
    (
        "gdpr-data/comments-prod-comments.csv",
        ["uuid", "parent_uuid", "type", "movie_name", "text", "created_at"],
        [],
    ),
    (
        "gdpr-data/rewatched_episode.csv",
        [
            "episode_id",
            "cpt",
            "created_at",
            "updated_at",
            "tv_show_name",
            "episode_season_number",
            "episode_number",
        ],
        [],
    ),
    (
        "gdpr-data/lists-prod-lists.csv",
        [
            "ordering",
            "objects",
            "s_key",
            "is_public",
            "type",
            "name",
            "created_at",
            "user_id",
            "description",
            "lists",
        ],
        [],
    ),
)


def _chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(side: int = _PICTURE_SIDE) -> bytes:
    """A square PNG with a soft gradient: any image library opens it, and it is the same bytes every time."""
    rows = b"".join(
        b"\x00" + bytes(value for x in range(side) for value in (x * 255 // side, y * 255 // side, 120))
        for y in range(side)
    )
    header = struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", header) + _chunk(b"IDAT", zlib.compress(rows, 9)) + _chunk(b"IEND", b"")
    )


def _csv(columns: list[str], rows: list[dict]) -> bytes:
    text = io.StringIO()
    writer = csv.DictWriter(text, fieldnames=columns)
    writer.writeheader()
    writer.writerows(rows)
    return text.getvalue().encode()


def tvtime_zip() -> bytes:
    """A TV Time export with one followed series (two episodes watched) and one film to watch, all invented."""
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w") as members:
        for name, columns, rows in _TVTIME_TABLES:
            members.writestr(zipfile.ZipInfo(name, date_time=_ZIP_DATE), _csv(columns, rows))
    return archive.getvalue()


def not_an_archive() -> bytes:
    """Plain text under an archive's name: no importer recognises it."""
    return b"this is not an export of anything\n" * 4


def app_package() -> bytes:
    """Bytes standing in for an app package: the server checks how a ZIP starts, stores and hashes it, no more."""
    return b"PK\x03\x04contract stand-in for an app package\n" * 64


def other_app_package() -> bytes:
    """A second package: the server refuses the bytes of one already published under another version."""
    return b"PK\x03\x04contract stand-in for another app package\n" * 64


FILES = {
    "png": png,
    "tvtime_zip": tvtime_zip,
    "not_an_archive": not_an_archive,
    "app_package": app_package,
    "other_app_package": other_app_package,
}


def variables() -> dict[str, object]:
    """The values every scenario starts with, usable as `{{name}}`."""
    return {
        "png_b64": base64.b64encode(png()).decode(),
        "not_base64": "@@not base64@@",
        "text_2001": "x" * 2001,
        "text_10001": "x" * 10001,
        "name_101": "n" * 101,
        "big_id": 2**40,
    }
