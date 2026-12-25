#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 15:35:11.076048
Revised: 2026/12/25 19:50:21.023904

Process entrypoints, with the server itself stubbed: `be` picking up the TLS
certificate and the uvicorn options it passes, the admin console-script
wrappers' exit codes, the app lifespan's dev-secret warning, and the
middleware stack with the abuse guard switched on.
"""

import asyncio
import logging
import sys

import pytest
from fastapi import FastAPI

from renar_backend import __main__ as be
from renar_backend import admin_cli, main, site_settings, update_check
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.site_settings import get_site_settings
from renar_backend.users.security import AbuseGuardMiddleware

# ---------------------------------------------------------------------------
# be (renar_backend.__main__)
# ---------------------------------------------------------------------------


def test_run_serves_https_when_the_certificate_exists(tmp_path, monkeypatch):
    cert, key = tmp_path / "fullchain.pem", tmp_path / "privkey.pem"
    cert.write_text("cert", encoding="utf-8")
    key.write_text("key", encoding="utf-8")
    monkeypatch.setattr(be, "_SSL_CERTFILE", cert)
    monkeypatch.setattr(be, "_SSL_KEYFILE", key)
    monkeypatch.setattr(be, "ensure_port_free", lambda host, port: None)
    pids = []
    monkeypatch.setattr(update_check, "write_server_pid", lambda port, scheme: pids.append((port, scheme)))
    monkeypatch.setattr(update_check, "remove_server_pid", lambda: pids.append("removed"))
    served = []
    monkeypatch.setattr(be, "_serve", served.append)

    be.run()

    assert served == [{"ssl_certfile": str(cert), "ssl_keyfile": str(key)}]
    assert pids == [(be._PORT, "https"), "removed"]


@pytest.fixture
def certificate(tmp_path, monkeypatch):
    cert, key = tmp_path / "fullchain.pem", tmp_path / "privkey.pem"
    monkeypatch.setattr(be, "_SSL_CERTFILE", cert)
    monkeypatch.setattr(be, "_SSL_KEYFILE", key)
    monkeypatch.setattr(be, "ensure_port_free", lambda host, port: None)
    monkeypatch.setattr(be, "_serve", lambda ssl_kwargs: pytest.fail("served"))
    return cert, key


def test_without_a_certificate_the_server_speaks_http(certificate):
    assert be._ssl_kwargs() == {}


@pytest.mark.parametrize("present", [0, 1])
def test_run_refuses_half_a_certificate(certificate, present):
    certificate[present].write_text("pem", encoding="utf-8")

    with pytest.raises(RuntimeError, match=certificate[1 - present].name):
        be.run()


def test_run_refuses_a_certificate_it_cannot_read(certificate):
    certificate[0].write_text("pem", encoding="utf-8")
    certificate[1].mkdir()  # opening a folder fails whatever the system's permissions

    with pytest.raises(RuntimeError, match="can't be read"):
        be.run()


def test_run_refuses_certificate_links_that_lead_nowhere(certificate, monkeypatch):
    monkeypatch.setattr(be.Path, "is_symlink", lambda path: path in certificate)  # Windows needs a right to make one

    with pytest.raises(RuntimeError, match="can't be read"):
        be.run()


def test_serve_runs_the_reloading_app_with_a_capped_shutdown(monkeypatch):
    calls = []
    monkeypatch.setattr(be.uvicorn, "run", lambda app, **kwargs: calls.append((app, kwargs)))

    be._serve({"ssl_certfile": "c.pem", "ssl_keyfile": "k.pem"})

    (app, kwargs), *rest = calls
    assert rest == []
    assert app == "renar_backend.main:asgi_app"
    assert kwargs["reload"] is True
    assert kwargs["reload_dirs"] == [be._SRC_DIR]
    assert kwargs["server_header"] is False
    assert kwargs["timeout_graceful_shutdown"] == 5
    assert (kwargs["ssl_certfile"], kwargs["ssl_keyfile"]) == ("c.pem", "k.pem")
    assert kwargs["log_config"]["root"]["handlers"] == ["app_console", "file", "errors_file"]


# ---------------------------------------------------------------------------
# admin console scripts
# ---------------------------------------------------------------------------


def test_unban_script_exits_0_when_nothing_is_recorded(client, monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["admin-unban", "203.0.113.7"])

    with pytest.raises(SystemExit) as exc:
        admin_cli.unban()

    assert exc.value.code == 0
    assert "203.0.113.7 has no ban or strike recorded." in capsys.readouterr().out


def test_unban_script_exits_with_the_command_status(client, monkeypatch):
    monkeypatch.setattr(sys, "argv", ["admin-unban", "not-an-ip"])

    with pytest.raises(SystemExit) as exc:
        admin_cli.unban()

    assert exc.value.code == 2


# ---------------------------------------------------------------------------
# main.py
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "secret",
    [
        "dev-only-secret-change-me-in-production-0000",
        "change-me-to-a-long-random-string",
        "short-but-not-a-placeholder",
    ],
    ids=["config-default", "env-example", "too-short"],
)
def test_lifespan_refuses_a_forgeable_secret_key(monkeypatch, caplog, secret):
    monkeypatch.setattr(settings, "secret_key", secret)
    monkeypatch.setattr(main, "exit_when_orphaned", lambda: None)
    monkeypatch.setattr(update_check, "write_worker_marker", lambda: None)
    monkeypatch.setattr(main.notifier, "start_periodic_tasks", lambda: pytest.fail("started with a forgeable key"))

    async def _cycle():
        async with main.lifespan(main.app):
            pass

    with caplog.at_level(logging.CRITICAL, logger=main.__name__), pytest.raises(RuntimeError, match="SECRET_KEY"):
        asyncio.run(_cycle())
    assert "not starting" in caplog.text


def test_lifespan_starts_with_a_real_secret_key(monkeypatch):
    monkeypatch.setattr(settings, "secret_key", "a-real-production-secret-0123456789")
    monkeypatch.setattr(main, "exit_when_orphaned", lambda: None)
    monkeypatch.setattr(update_check, "write_worker_marker", lambda: None)
    started = []

    async def _idle():
        await asyncio.sleep(3600)

    def _start():
        task = asyncio.get_running_loop().create_task(_idle())
        started.append(task)
        return [task]

    monkeypatch.setattr(main.notifier, "start_periodic_tasks", _start)

    async def _cycle():
        async with main.lifespan(main.app):
            pass

    asyncio.run(_cycle())
    assert started and started[0].cancelled()


@pytest.mark.parametrize("abuse_guard", [True, False])
def test_middleware_stack_puts_the_abuse_guard_outside_usage_tracking(abuse_guard):
    target = FastAPI()

    main.install_middleware(target, abuse_guard=AbuseGuardMiddleware if abuse_guard else None)

    names = [m.cls.__name__ for m in target.user_middleware]
    expected = ["CORSMiddleware", "OriginCheckMiddleware", "SecurityHeadersMiddleware"]
    if abuse_guard:
        expected.append(AbuseGuardMiddleware.__name__)
    # the Access gate sits inside the abuse guard, so bans apply first
    expected += ["CloudflareAccessMiddleware", "UsageTrackingMiddleware", "BodyLimitMiddleware"]
    assert names == expected


@pytest.fixture
def lifespan_without_guard(monkeypatch):
    """The app's lifespan with the abuse guard off and its background work
    stubbed, and a settings cache that refreshes every 10 ms."""
    monkeypatch.setattr(settings, "secret_key", "a-real-production-secret-0123456789")
    monkeypatch.setattr(settings, "abuse_guard_enabled", False)
    monkeypatch.setattr(main, "exit_when_orphaned", lambda: None)
    monkeypatch.setattr(update_check, "write_worker_marker", lambda: None)
    monkeypatch.setattr(main.notifier, "start_periodic_tasks", lambda: [])
    monkeypatch.setattr(site_settings, "_CACHE_TTL", 0.01)
    monkeypatch.setattr(site_settings, "_cached", None)
    monkeypatch.setattr(site_settings, "_cache_ts", 0.0)


def _store_trust(value: bool) -> None:
    with SessionLocal() as db:
        get_site_settings(db).trust_proxy_headers = value
        db.commit()


async def _snapshot_follows_a_change() -> None:
    async with main.lifespan(main.app):
        assert site_settings.snapshot().trust_proxy_headers is True  # loaded before any request
        _store_trust(False)
        for _ in range(500):
            if not site_settings.snapshot().trust_proxy_headers:
                return
            await asyncio.sleep(0.01)
        raise AssertionError("keep_fresh never refreshed the snapshot")


def test_lifespan_keeps_the_settings_snapshot_fresh_with_the_abuse_guard_off(lifespan_without_guard):
    """client_ip reads site_settings.snapshot(). With ABUSE_GUARD_ENABLED=false
    nothing else refreshes it, so the lifespan must: load it before the first
    request, then keep_fresh() picks up a later change. The config default
    (trust_proxy_headers off) is what a stale snapshot would still show."""
    with SessionLocal() as db:
        original = get_site_settings(db).trust_proxy_headers
    _store_trust(True)
    try:
        asyncio.run(_snapshot_follows_a_change())
    finally:
        _store_trust(original)
