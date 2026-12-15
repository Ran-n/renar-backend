#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/09 09:40:00.000000
Revised: 2026/12/10 00:20:03.730802

Per-endpoint usage tracking middleware and the admin usage dashboard, its
per-endpoint drill-down, and the per-user library drill-down.
"""

from conftest import hard_delete, register
from fastapi import FastAPI
from fastapi.responses import StreamingResponse
from fastapi.testclient import TestClient

from renar_backend.database import SessionLocal
from renar_backend.models import EndpointStat, RequestDay, utcnow
from renar_backend.users import usage, usage_counts


def _stats():
    usage_counts.flush()
    db = SessionLocal()
    try:
        return db.query(EndpointStat).all()
    finally:
        db.close()


def _count(method, path, user_id=...):
    usage_counts.flush()
    db = SessionLocal()
    try:
        q = db.query(EndpointStat).filter(EndpointStat.method == method, EndpointStat.path == path)
        if user_id is not ...:
            q = (
                q.filter(EndpointStat.user_id.is_(None))
                if user_id is None
                else q.filter(EndpointStat.user_id == user_id)
            )
        rows = q.all()
        return sum(r.count for r in rows)
    finally:
        db.close()


# ---------- tracking middleware ----------


def test_authenticated_request_recorded(client, alice):
    user, headers = alice
    before = _count("GET", "/auth/me", user["id"])
    client.get("/auth/me", headers=headers)
    client.get("/auth/me", headers=headers)
    assert _count("GET", "/auth/me", user["id"]) == before + 2


def test_templated_path_is_bucketed_not_exploded(client, alice):
    _, headers = alice
    item = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.get(f"/media/{item['id']}", headers=headers)
    client.get(f"/media/{item['id']}", headers=headers)
    # The route template is stored, so repeated IDs collapse into one row.
    assert _count("GET", "/media/{item_id}") == 2
    paths = {s.path for s in _stats()}
    assert not any(p.rstrip("/").endswith(str(item["id"])) for p in paths)


def test_anonymous_request_recorded_with_null_user(client):
    register(client, "alice")
    client.post("/auth/login", data={"username": "alice", "password": "password123"})
    assert _count("POST", "/auth/login", None) >= 1


def test_root_and_health_not_tracked(client):
    client.get("/")
    client.get("/health")
    paths = {s.path for s in _stats()}
    assert "/" not in paths
    assert "/health" not in paths


def test_admin_pages_not_tracked(client, admin_enabled):
    usage_counts.flush()
    client.get("/admin", headers=admin_enabled)
    usage_counts.flush()
    client.get("/admin/usage", headers=admin_enabled)
    assert not any(s.path.startswith("/admin") for s in _stats())


# ---------- usage dashboard ----------


def test_usage_page_requires_auth(client, admin_enabled):
    assert client.get("/admin/usage", follow_redirects=False).status_code == 303  # to the login page


def test_usage_overview_shows_endpoint(client, admin_enabled, alice):
    _, headers = alice
    client.get("/auth/me", headers=headers)
    usage_counts.flush()
    r = client.get("/admin/usage", headers=admin_enabled)
    assert r.status_code == 200
    assert "Requests by endpoint" in r.text
    # method + path render in separate elements; the path keeps its true case
    assert ">/auth/me<" in r.text
    assert "/Auth/Me" not in r.text  # the old capitalize bug must stay gone
    assert 'class="ep-method' in r.text
    assert "Connections per day" in r.text
    assert "New signups per day" in r.text


def test_usage_appears_in_dashboard(client, admin_enabled):
    usage_counts.flush()
    r = client.get("/admin", headers=admin_enabled)
    assert 'href="/admin/usage"' in r.text


# ---------- endpoint drill-down ----------


def test_endpoint_detail_requires_auth(client, admin_enabled):
    assert (
        client.get("/admin/usage/endpoint?method=GET&path=/media", follow_redirects=False).status_code == 303
    )  # to the login page


def test_endpoint_detail_lists_callers(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers)
    usage_counts.flush()
    r = client.get("/admin/usage/endpoint?method=POST&path=/media", headers=admin_enabled)
    assert r.status_code == 200
    assert user["username"] in r.text
    assert f'href="/admin/users/{user["id"]}"' in r.text  # links back to the user


# ---------- library drill-down ----------


def test_user_library_filters_by_type(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers)
    client.post("/media", json={"media_type": "tv_show", "title": "Dune: Prophecy"}, headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}/library?media_type=film", headers=admin_enabled)
    assert r.status_code == 200
    assert "Heat" in r.text
    assert "Dune: Prophecy" not in r.text


def test_user_library_filters_by_status(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat", "status": "completed"}, headers=headers)
    client.post("/media", json={"media_type": "film", "title": "Dark", "status": "watching"}, headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}/library?status=completed", headers=admin_enabled)
    assert r.status_code == 200
    assert "Heat" in r.text
    assert "Dark" not in r.text


def test_user_library_unknown_user_not_found(client, admin_enabled):
    assert client.get("/admin/users/9999/library", headers=admin_enabled).status_code == 404


def test_user_detail_links_to_library(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert f"/admin/users/{user['id']}/library?media_type=film" in r.text


# ---------- per-user endpoint aggregate + full breakdown ----------


def test_user_detail_shows_requests_per_day_chart(client, admin_enabled, alice):
    user, headers = alice
    for _ in range(3):
        client.get("/auth/me", headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert r.status_code == 200
    assert "Requests per day" in r.text
    assert f"/admin/users/{user['id']}/endpoints" in r.text  # link into the full breakdown


def test_authenticated_request_records_request_day(client, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    client.get("/auth/me", headers=headers)
    usage_counts.flush()
    db = SessionLocal()
    try:
        rows = db.query(RequestDay).filter(RequestDay.user_id == user["id"]).all()
        assert len(rows) == 1  # same day collapses into one row
        assert rows[0].count >= 2
    finally:
        db.close()


def test_anonymous_request_records_no_request_day(client):
    register(client, "alice")
    client.post("/auth/login", data={"username": "alice", "password": "password123"})
    usage_counts.flush()
    db = SessionLocal()
    try:
        assert db.query(RequestDay).count() == 0  # only authenticated requests count
    finally:
        db.close()


def test_user_endpoints_full_page_lists_all(client, admin_enabled, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    item = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.get(f"/media/{item['id']}", headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}/endpoints", headers=admin_enabled)
    assert r.status_code == 200
    assert ">/auth/me<" in r.text
    assert ">/media/{item_id}<" in r.text


def test_user_endpoints_full_page_requires_auth(client, admin_enabled, alice):
    user, _ = alice
    assert (
        client.get(f"/admin/users/{user['id']}/endpoints", follow_redirects=False).status_code == 303
    )  # to the login page


def test_user_endpoints_unknown_user_not_found(client, admin_enabled):
    assert client.get("/admin/users/9999/endpoints", headers=admin_enabled).status_code == 404


def test_chart_bars_expose_hover_value(client, admin_enabled, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    usage_counts.flush()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled).text
    # bars carry the value in data-tip, and the floating tooltip is wired up
    assert 'data-tip="' in r
    assert 'id="chart-tip"' in r
    assert "getElementById('chart-tip')" in r


# ---------- cascade on delete ----------


def test_admin_delete_user_removes_endpoint_stats(client, admin_enabled, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    assert _count("GET", "/auth/me", user["id"]) >= 1

    assert (
        client.post(f"/admin/users/{user['id']}/delete", headers=admin_enabled, follow_redirects=False).status_code
        == 303
    )

    db = SessionLocal()
    try:
        assert db.query(EndpointStat).filter(EndpointStat.user_id == user["id"]).count() == 0
        assert db.query(RequestDay).filter(RequestDay.user_id == user["id"]).count() == 0
    finally:
        db.close()


def test_self_delete_removes_usage_rows(client, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    hard_delete(user["id"])
    usage_counts.flush()  # the hits counted before the delete are written after it

    db = SessionLocal()
    try:
        # the trailing DELETE /auth/me request must not resurrect rows for the
        # now-deleted user (no dangling FK)
        assert db.query(EndpointStat).filter(EndpointStat.user_id == user["id"]).count() == 0
        assert db.query(RequestDay).filter(RequestDay.user_id == user["id"]).count() == 0
    finally:
        db.close()


# ---------- counted in memory, written by a flush ----------


def test_a_request_writes_nothing_until_a_flush(client, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)
    db = SessionLocal()
    try:
        assert db.query(EndpointStat).filter(EndpointStat.path == "/auth/me").count() == 0
    finally:
        db.close()
    assert _count("GET", "/auth/me", user["id"]) == 1  # _count flushes first


def test_counting_holds_no_connection(client, alice, monkeypatch):
    """The request's own connection is the only one it ever takes."""
    from renar_backend.database import engine

    _, headers = alice
    held = []
    monkeypatch.setattr(usage_counts, "count", lambda *args: held.append(engine.pool.checkedout()))
    client.get("/auth/me", headers=headers)
    assert held == [0]


def test_event_streams_are_recorded_while_they_run(monkeypatch):
    app = FastAPI()
    app.add_middleware(usage.UsageTrackingMiddleware)
    order = []
    monkeypatch.setattr(usage_counts, "count", lambda *args: order.append("recorded"))

    async def _stream():
        order.append("streamed")
        yield "data: x\n\n"

    @app.get("/stream")
    def stream():
        return StreamingResponse(_stream(), media_type="text/event-stream")

    assert TestClient(app).get("/stream").text == "data: x\n\n"
    assert sorted(order) == ["recorded", "streamed"]


# ---------- anonymous rows: one per route, never split ----------


def test_anonymous_calls_merge_into_one_row_per_route():
    usage_counts.count("GET", "/anon-merge", None)
    usage_counts.flush()
    usage_counts.count("GET", "/anon-merge", None)
    rows = [s for s in _stats() if s.path == "/anon-merge"]
    assert len(rows) == 1
    assert rows[0].user_id is None
    assert rows[0].count == 2


def test_a_request_from_a_deleted_user_is_attributed_to_no_one():
    usage_counts.count("GET", "/deleted-user", 999_999)  # no such user: the self-delete race
    rows = [s for s in _stats() if s.path == "/deleted-user"]
    assert [(r.user_id, r.count) for r in rows] == [(None, 1)]


def test_the_database_keeps_one_anonymous_row_per_route():
    """UNIQUE NULLS NOT DISTINCT: a second anonymous row for the same route is refused."""
    import pytest
    from sqlalchemy.exc import IntegrityError

    db = SessionLocal()
    try:
        db.add(EndpointStat(method="GET", path="/dup-anon", user_id=None, count=1, last_at=utcnow()))
        db.commit()
        db.add(EndpointStat(method="GET", path="/dup-anon", user_id=None, count=1, last_at=utcnow()))
        with pytest.raises(IntegrityError):
            db.commit()
    finally:
        db.rollback()
        db.close()
