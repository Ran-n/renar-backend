#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:02.131602
Revised: 2026/12/20 17:56:54.772251

Contract (items 58, 59, 60, 61 and 66): the watch history fields renar-frontend reads are
in the published OpenAPI schemas, and the five routes that record a watch declare the
X-UTC-Offset header. A field dropped from a schema would vanish from responses silently
(response_model filters it), so it is pinned here.
"""

import pytest

from renar_backend.main import app

pytestmark = pytest.mark.contract

_FIELDS = {
    "StatusChangeOut": {"status", "changed_at"},
    "DiaryEntryOut": {"watched_at", "utc_offset_minutes", "date_origin", "screen", "provider_id"},
    "EpisodeWatchOut": {"watched_at", "utc_offset_minutes", "screen", "provider_id"},
    "WatchEventOut": {"watched_at", "utc_offset_minutes", "date_origin", "screen", "provider_id", "is_initial"},
    "StreamingProviderOut": {"id", "name", "logo_url"},
    "LibraryEntryOut": {"last_watched_at"},
}
_WATCH_ROUTES = [
    ("/media", "post"),
    ("/media/{item_id}", "patch"),
    ("/media/{item_id}/episodes/{season}/{episode}", "put"),
    ("/media/{item_id}/episodes/bulk", "post"),
    ("/media/{item_id}/rewatch", "post"),
]


@pytest.mark.parametrize(("schema", "fields"), sorted(_FIELDS.items()))
def test_each_watch_history_schema_carries_its_fields(schema, fields):
    properties = app.openapi()["components"]["schemas"][schema]["properties"]
    assert fields <= properties.keys()


@pytest.mark.parametrize(("path", "method"), _WATCH_ROUTES)
def test_each_route_that_records_a_watch_declares_the_clock_header(path, method):
    operation = app.openapi()["paths"][path][method]
    headers = {p["name"].lower() for p in operation.get("parameters", []) if p["in"] == "header"}
    assert "x-utc-offset" in headers
