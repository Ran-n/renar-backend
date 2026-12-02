#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 13:01:13.902873
Revised: 2026/12/01 13:01:13.902873

Builds the GDPR export ZIP that the tvtime importer reads, for the import tests.

Each keyword argument is one table's rows; a missing table is an empty CSV with its header.
"""

import csv
import io
import zipfile

# (keyword, member name in the ZIP, CSV header)
_MEMBERS = (
    ("shows", "gdpr-data/user_tv_show_data.csv", ["tv_show_id", "tv_show_name", "is_favorited"]),
    ("followed", "gdpr-data/followed_tv_show.csv", ["tv_show_id", "archived"]),
    ("for_later", "gdpr-data/user_show_special_status.csv", ["tv_show_id", "status"]),
    ("rates", "gdpr-data/tv_show_rate.csv", ["tv_show_id", "rating"]),
    ("episode_events", "gdpr-data/tracking-prod-records-v2.csv", ["s_id", "s_no", "ep_no", "created_at"]),
    (
        "movie_events",
        "gdpr-data/tracking-prod-records.csv",
        ["movie_name", "type", "runtime", "release_date", "created_at", "uuid"],
    ),
    ("show_comments", "gdpr-data/show_comment.csv", ["id", "parent_comment_id", "tv_show_id", "comment", "created_at"]),
    (
        "episode_comments",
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
    ),
    (
        "movie_comments",
        "gdpr-data/comments-prod-comments.csv",
        ["uuid", "parent_uuid", "type", "movie_name", "text", "created_at"],
    ),
    (
        "rewatches",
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
    ),
    (
        "lists",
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
    ),
)


def _csv_bytes(rows: list[dict], fieldnames: list[str]) -> bytes:
    buf = io.StringIO()
    writer = csv.DictWriter(buf, fieldnames=fieldnames)
    writer.writeheader()
    for row in rows:
        writer.writerow(row)
    return buf.getvalue().encode("utf-8")


def build_gdpr_zip(**tables: list[dict]) -> bytes:
    unknown = tables.keys() - {key for key, _, _ in _MEMBERS}
    if unknown:
        raise TypeError(f"unknown GDPR tables: {sorted(unknown)}")
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        for key, member, columns in _MEMBERS:
            zf.writestr(member, _csv_bytes(tables.get(key) or [], columns))
    return buf.getvalue()


def make_list_row(**fields: str) -> dict:
    """One row of lists-prod-lists.csv; keyword fields override the defaults."""
    row = {
        "ordering": "0",
        "objects": "",
        "s_key": "my-list-uuid",
        "is_public": "false",
        "type": "list",
        "name": "",
        "created_at": "2023-01-12 00:00:00",
        "user_id": "42",
        "description": "",
        "lists": "",
    }
    if "row_type" in fields:
        fields["type"] = fields.pop("row_type")
    unknown = fields.keys() - row.keys()
    if unknown:
        raise TypeError(f"unknown list row fields: {sorted(unknown)}")
    return row | fields
