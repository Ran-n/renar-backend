#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:13.871671
Revised: 2026/12/25 19:50:20.295272
"""

import logging
import re
from copy import deepcopy
from pathlib import Path

import uvicorn
from uvicorn.config import LOGGING_CONFIG

from renar_backend import update_check
from renar_backend._devserver import ensure_port_free
from renar_backend.config import settings

# Absolute, not "src": a relative reload dir resolves against wherever `be`
# was launched from, and uvicorn watches a nonexistent path without
# complaint — hot-reload then silently never fires.
_SRC_DIR = str(Path(__file__).resolve().parents[1])
_BACKEND_DIR = Path(__file__).resolve().parents[2]
# Log files roll over at midnight UTC and are kept this many days, then
# deleted: the retention period the privacy policy states (GDPR art. 13).
LOG_RETENTION_DAYS = 30
_LOG_FILE = _BACKEND_DIR / "logs" / "renar-backend.log"
# WARNING+ only, same records as _LOG_FILE — lets a crash/error check skim
# one small file instead of grepping the full (mostly INFO/access-log) one.
_ERROR_LOG_FILE = _BACKEND_DIR / "logs" / "renar-backend-errors.log"

_HOST = "0.0.0.0"  # nosec B104  # must listen on all interfaces for LAN/mobile clients
_PORT = 8000

# Let's Encrypt cert for api.renar.app (DNS-01 via certbot-dns-cloudflare —
# see docs/design-decisions.md's HTTPS entry for why DNS-01, not HTTP-01: an
# unrelated service already owns port 80 on this host). `certs/` is
# gitignored — nothing here ships in the repo, only exists on this
# deployment once `certbot certonly` has been run. Falls back to plain HTTP
# below when neither file is present (a fresh checkout, or local dev before
# ever running certbot) rather than crashing; with only one of them, or one that
# can't be read, it refuses to start (_ssl_kwargs) — this is the only run() this
# module has, used for both the public deployment and same-machine local
# dev, and dev shouldn't be blocked on a cert existing.
#
# The cert is only valid for the literal hostname api.renar.app, not
# 127.0.0.1/localhost — connecting to this port by IP once HTTPS is active
# will fail hostname validation. For local dev over HTTPS, add a hosts-file
# entry (`127.0.0.1 api.renar.app`, needs an elevated editor on Windows —
# C:\Windows\System32\drivers\etc\hosts) and connect to
# https://api.renar.app:8000 instead: resolves straight to loopback, no
# router round-trip, and the hostname still matches the real cert — no
# separate self-signed cert or per-device CA install needed.
_CERT_LIVE_DIR = _BACKEND_DIR / "certs" / "certbot-config" / "live" / "api.renar.app"
_SSL_CERTFILE = _CERT_LIVE_DIR / "fullchain.pem"
_SSL_KEYFILE = _CERT_LIVE_DIR / "privkey.pem"

# Frontend polls these on a timer / fetches images in bulk; logging every hit just drowns out real traffic.
# Only the console is quieted — the file handler below keeps every request, filter-free.
_QUIET_PATHS = re.compile(r"(/import/\w+/status|/auth/me|/images/|/auth/turnstile-token/)\b")


class _QuietPollingFilter(logging.Filter):
    def filter(self, record: logging.LogRecord) -> bool:
        return not _QUIET_PATHS.search(record.getMessage())


# The Turnstile widget hands its solved token over in the query string; the
# access log (kept 30 days on disk) gets the request line without it.
_SECRET_QUERY = re.compile(r"([?&]token=)[^&\s]*")


class _RedactSecretsFilter(logging.Filter):
    """Blanks secret query values in uvicorn's access lines, for every handler."""

    def filter(self, record: logging.LogRecord) -> bool:
        if isinstance(record.args, tuple):
            record.args = tuple(
                _SECRET_QUERY.sub(r"\1[redacted]", arg) if isinstance(arg, str) else arg for arg in record.args
            )
        record.msg = _SECRET_QUERY.sub(r"\1[redacted]", str(record.msg))
        return True


def _add_filters(config: dict) -> None:
    config["filters"] = {
        "quiet_polling": {"()": f"{__name__}._QuietPollingFilter"},
        "redact_secrets": {"()": f"{__name__}._RedactSecretsFilter"},
    }
    config["handlers"]["access"]["filters"] = ["quiet_polling"]


def _add_formatters_and_console(config: dict) -> None:
    # Plain (no ANSI) formatter for the file handlers, matching main.py's old
    # logging.basicConfig format. DefaultFormatter decides
    # on colour by checking sys.stderr.isatty() globally, ignoring which handler it's
    # attached to, so it can't be reused as-is for the file without leaking escape codes.
    config["formatters"]["app"] = {
        "format": "%(asctime)s [%(levelname)-8s] %(name)s: %(message)s",
        "datefmt": "%Y-%m-%d %H:%M:%S",
    }
    # The console gets its own skimmable line (short time, aligned level and
    # logger columns, colour on a terminal — see logging_setup.py); the
    # files below keep the full plain one.
    config["formatters"]["app_console"] = {"()": "renar_backend.logging_setup.ConsoleFormatter"}
    config["handlers"]["app_console"] = {
        "class": "logging.StreamHandler",
        "formatter": "app_console",
        "stream": "ext://sys.stderr",
    }


def _add_file_handlers(config: dict) -> None:
    config["handlers"]["file"] = {
        "formatter": "app",
        "class": "logging.handlers.TimedRotatingFileHandler",
        "filename": str(_LOG_FILE),
        "when": "midnight",
        "utc": True,
        "backupCount": LOG_RETENTION_DAYS,
        "encoding": "utf-8",
    }
    config["handlers"]["errors_file"] = {
        "formatter": "app",
        "class": "logging.handlers.TimedRotatingFileHandler",
        "filename": str(_ERROR_LOG_FILE),
        "when": "midnight",
        "utc": True,
        "backupCount": LOG_RETENTION_DAYS,
        "encoding": "utf-8",
        "level": "WARNING",
    }


def _route_loggers(config: dict) -> None:
    # uvicorn's own loggers keep their coloured console handler and gain the file handlers.
    # uvicorn.error (unhandled exception tracebacks) propagates into "uvicorn" — no separate
    # entry needed for it to reach errors_file too.
    config["loggers"]["uvicorn"]["handlers"].extend(["file", "errors_file"])
    config["loggers"]["uvicorn.access"]["handlers"].append("file")
    config["loggers"]["uvicorn.access"]["filters"] = ["redact_secrets"]
    # Root logger: this is what every renar_backend.* module logger propagates to.
    # basicConfig() in main.py becomes a no-op once this runs, since it only acts when
    # the root logger has no handlers yet — so this replaces it, not duplicates it.
    config["root"] = {"handlers": ["app_console", "file", "errors_file"], "level": settings.log_level}


def _log_config() -> dict:
    _LOG_FILE.parent.mkdir(parents=True, exist_ok=True)
    config = deepcopy(LOGGING_CONFIG)
    _add_filters(config)
    _add_formatters_and_console(config)
    _add_file_handlers(config)
    _route_loggers(config)
    return config


def _readable(path: Path) -> bool:
    """False when there is no such file; OSError when it is there and can't be
    read, a link to a missing file included (certbot's are links)."""
    try:
        with path.open("rb"):
            return True
    except FileNotFoundError:
        if path.is_symlink():
            raise
        return False


def _ssl_kwargs() -> dict[str, str]:
    """uvicorn's TLS options, none without a certificate. Half a certificate or an
    unreadable one stops the start-up: plain HTTP would send passwords in the clear."""
    try:
        cert, key = _readable(_SSL_CERTFILE), _readable(_SSL_KEYFILE)
    except OSError as exc:
        raise RuntimeError(f"not starting: a TLS certificate file can't be read ({exc})") from exc
    if cert != key:
        missing = _SSL_KEYFILE if cert else _SSL_CERTFILE
        raise RuntimeError(f"not starting: only half of the TLS certificate is there, {missing} is missing")
    return {"ssl_certfile": str(_SSL_CERTFILE), "ssl_keyfile": str(_SSL_KEYFILE)} if cert else {}


def run():
    ensure_port_free(_HOST, _PORT)
    ssl_kwargs = _ssl_kwargs()
    # The admin panel's self-update needs to know a reloader is running
    # (it restarts the worker by changing files) and where to probe it.
    update_check.write_server_pid(_PORT, "https" if ssl_kwargs else "http")
    try:
        _serve(ssl_kwargs)
    finally:
        update_check.remove_server_pid()


def _serve(ssl_kwargs: dict) -> None:
    uvicorn.run(
        "renar_backend.main:asgi_app",
        host=_HOST,
        port=_PORT,
        reload=True,
        reload_dirs=[_SRC_DIR],
        server_header=False,  # don't advertise "uvicorn" + version to scanners
        log_config=_log_config(),
        # Without this, shutdown waits forever for open connections to close
        # (uvicorn's own default) — but /events (routers/events.py) holds an
        # SSE stream open indefinitely, only ending when the client
        # disconnects. A single Ctrl+C would then just hang logging "Waiting
        # for connections to close" until every connected frontend session
        # closed its stream, needing a second Ctrl+C to force-exit. This
        # caps that wait instead of relying on the user to force it.
        timeout_graceful_shutdown=5,
        **ssl_kwargs,
    )


if __name__ == "__main__":
    run()
