#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.143586
Revised: 2026/12/29 18:55:51.327138
"""

from pathlib import Path
from typing import Literal

from pydantic import Field, field_validator, model_validator
from pydantic_settings import BaseSettings, SettingsConfigDict

# Repo root in the src layout (src/renar_backend/config.py -> two up).
# Anchoring here instead of the CWD keeps `.env` and a relative MEDIA_DIR
# working no matter which directory the server was launched from; a
# non-editable install should set both explicitly (absolute) anyway.
_ROOT = Path(__file__).resolve().parents[2]

# Settings that only the Rust server reads (docs/environment-variables.md). Both servers
# share one `.env`, and an unknown name there refuses to start.
_RUST_ONLY = (
    "db_max_connections",
    "leaks_proxy_url",
    "opensubtitles_api_key",
    "server_host",
    "server_max_connections",
    "server_port",
    "update_dir",
    "xrel_enabled",
)


class Settings(BaseSettings):
    # The CWD `.env` (second entry) wins over the repo one when both exist.
    model_config = SettingsConfigDict(
        env_file=(str(_ROOT / ".env"), ".env"),
        env_file_encoding="utf-8",
        # A validation error must never print the offending value: these
        # are secrets (a leftover plain ADMIN_PASSWORD above all).
        hide_input_in_errors=True,
    )

    # Secrets carry repr=False: a failing assertion or a log line that prints
    # these settings must not print them.

    log_level: Literal["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"] = "INFO"
    secret_key: str = Field(default="dev-only-secret-change-me-in-production-0000", repr=False)
    database_url: str = Field(repr=False)  # holds the password
    access_token_expire_minutes: int = 60 * 24 * 7  # one week
    # Postgres time limits on the request handlers' transactions (database.py):
    # a statement running longer is cancelled, a transaction left idle longer is ended.
    # At least a second each: 0 would turn the limit off, a negative value fail every request.
    db_statement_timeout_s: int = Field(default=30, ge=1)
    db_idle_transaction_timeout_s: int = Field(default=600, ge=1)
    cors_origins: list[str] = ["http://localhost:8550", "http://127.0.0.1:8550"]
    tmdb_api_key: str = Field(default="", repr=False)
    # optional: TV Time import matching. Used first to retry a TMDB search
    # under TVDB's own name/aliases, and — if TMDB has no match at all — as
    # a genuine fallback identity/data source of its own; see
    # users/tvtime_import.py's TVDB fallback and docs/design-decisions.md.
    tvdb_api_key: str = Field(default="", repr=False)
    # Cloudflare Turnstile (challenges.cloudflare.com) on /auth/register.
    # Site key is public — served back to clients via /auth/registration-status
    # so the register screen can build the widget without a separate config
    # round trip. Secret key never leaves the backend. The admin toggle skips
    # the check entirely when off; with the toggle on, an
    # empty secret refuses registration with 503 (never an unchecked pass). The
    # on/off switch itself is `registration_open`-style (see below) — a seed
    # default here, owned live by the admin panel from then on.
    prod_turnstile_site_key: str = ""
    prod_turnstile_secret_key: str = Field(default="", repr=False)
    # Second widget pair, scoped to `localhost` in Cloudflare, for requests
    # arriving at a dev hostname (SiteSettings.turnstile_dev_hostnames, admin
    # panel, seeded below) from this machine, instead of the prod domain. Which
    # pair applies is decided purely from the request's own Host header and
    # socket peer (see turnstile_site_key_for/turnstile_secret_key_for and
    # routers/auth.py's _turnstile_dev_hostnames) — no client-sent
    # flag, nothing to remember to flip. Any other request
    # always gets the prod pair regardless of what any other client happens
    # to be doing.
    dev_turnstile_site_key: str = ""
    dev_turnstile_secret_key: str = Field(default="", repr=False)
    # Seed default only — SiteSettings.turnstile_dev_hostnames (admin panel,
    # Registration section) owns the live value from first read onward, same
    # as exempt_ips below.
    turnstile_dev_hostnames: list[str] = []
    # Brevo (transactional email) for the registration/email-change confirmation
    # codes. Empty key means nothing is sent (and no code is logged) — see
    # users/email_confirmation.py::
    # send_confirmation_email — so this stays safe to leave unset until a
    # verified sending domain exists.
    brevo_api_key: str = Field(default="", repr=False)
    # Seed defaults only — the admin panel (<ADMIN_PATH>/settings) owns the
    # live value from first read onward, same as the anti-abuse knobs below.
    email_sender_address: str = "noreply@renar.app"
    email_sender_name: str = "Renar"
    confirmation_code_ttl_minutes: int = 15
    email_confirmation_grace_days: int = 7  # days before an unconfirmed account is blocked at login
    unconfirmed_account_cleanup_days: int = 14  # days before an unconfirmed account is deleted
    media_dir: str = "./media"  # root of the content-addressed file store
    # The retired shared admin login. No longer read: only accounts granted a
    # role (`uv run admin-grant`) sign in. Kept so a leftover line stops the
    # server at boot (users/admin_accounts.py's leftover_login_problem)
    # instead of being silently ignored; the commands still load with them,
    # so the owner can grant an account before deleting them.
    admin_username: str = Field(default="", repr=False)
    admin_password_hash: str = Field(default="", repr=False)
    admin_password: str = Field(default="", repr=False)
    admin_totp_secret: str = Field(default="", repr=False)
    # Bearer token for the admin routes scripts call (the APK upload from
    # renar-frontend's `uv run build apk --split --publish`), which can't type
    # an authenticator code. Empty disables that way in.
    admin_api_token: str = Field(default="", repr=False)
    # The 32-byte key that encrypts each admin account's authenticator secret
    # (users/admin_crypto.py). Kept outside the database so a dump alone can't
    # make codes; created on first use with mode 0600. Relative = next to .env.
    admin_key_file: str = "admin.key"
    # The Cloudflare Access service token of the admin phone app (renar-admin-phone),
    # put in the pairing QR so a paired phone gets past Access; set both or neither.
    cf_access_phone_client_id: str = Field(default="", repr=False)
    cf_access_phone_client_secret: str = Field(default="", repr=False)
    # Where the admin panel lives. Rename it (e.g. /panel-x7k2) and the
    # default /admin location automatically becomes a honeypot.
    admin_path: str = "/admin"
    # Cloudflare Access in front of the admin path (prod): the team domain
    # (e.g. renar.cloudflareaccess.com) and the application's Audience tag.
    # Both set: admin requests must carry Access's signed header (see
    # users/cf_access.py). Both empty (dev): no check. One alone stops the boot.
    cf_access_team_domain: str = ""
    cf_access_aud: str = ""
    # Shared secret for the frontend web server's own anti-abuse guard to
    # check/report banned_ips over /svc/bans (see routers/svc.py). Empty
    # means the endpoints stay 404 to everyone, same as an unset admin panel.
    internal_service_secret: str = Field(default="", repr=False)
    # The admin panel's Server Update reads the latest release from every one of
    # these forges (release_feeds.py): GitHub's "latest release" JSON (Forgejo
    # shares its shape) and GitLab's "latest release permalink". The forges
    # must agree on the newest tag; one that can't be reached is left out. The update
    # installs that release's signed renar_backend-<version>.tar.gz (tarball mode) or
    # moves a git checkout to its tag once the tag matches that tarball (git mode).
    # Replaced by UPDATE_FEEDS (2026-12): still accepted so a .env that sets it keeps
    # starting, but ignored; the update check logs a WARNING while it is set.
    update_release_url: str = ""
    update_feeds: list[str] = [
        "https://api.github.com/repos/Ran-n/renar-backend/releases/latest",
        "https://gitlab.com/api/v4/projects/Ran-n%2Frenar-backend/releases/permalink/latest",
    ]

    # anti-abuse (see security.py); the API is exposed to the open internet.
    # Limits are per IP, and one IP can be a whole office or CGNAT pool of
    # legitimate users — so limits are generous, throttling (429 + Retry-After)
    # is the normal response, and bans are reserved for unambiguous scanners.
    #
    # `abuse_guard_enabled` gates whether AbuseGuardMiddleware is installed on
    # the app at all (see main.py) — a boot-time decision. Tests turn this off
    # (single-IP traffic); toggling it in production means an `.env` edit +
    # restart, not an admin-panel action.
    #
    # Everything else below is only a seed default + DB-unreachable fallback:
    # site_settings.get_site_settings() copies these into the `site_settings`
    # DB row on first read, and the admin panel (<ADMIN_PATH>/settings) owns
    # the live value from then on — editable without a restart or `.env` edit.
    abuse_guard_enabled: bool = True
    enable_docs: bool = False  # /docs + /openapi.json advertise the API surface to scanners
    registration_open: bool = True
    turnstile_enabled: bool = True  # off falls back to IP rate-limiting only, no Turnstile keys needed
    trust_proxy_headers: bool = False  # true ONLY behind a reverse proxy/CDN (X-Forwarded-For)
    exempt_ips: list[str] = ["127.0.0.1", "::1"]  # monitoring, local tooling
    # Persisted TMDB copies (tmdb_cache table) younger than this are served
    # without contacting TMDB; older ones refresh on access and only served
    # stale when TMDB is unreachable (see tmdb/tmdb_store.py::_is_fresh).
    tmdb_db_cache_hours: int = 24
    rate_limit_per_minute: int = 600  # soft per-IP ceiling: throttles, never bans
    flood_ban_per_minute: int = 2000  # unambiguous flood: temp ban
    auth_rate_limit_per_minute: int = 30  # login/register requests per IP (throttle)
    register_per_hour_per_ip: int = 20  # new accounts per IP per hour (throttle)
    username_check_per_minute: int = 60  # signup's live username checks per IP (throttle)
    login_backoff_threshold: int = 5  # failed logins per (account, ip) before backoff
    login_backoff_account_threshold: int = 30  # failed logins per account across all IPs
    login_backoff_minutes: int = 15
    probe_ban_threshold: int = 12  # requests to nonexistent routes before a ban
    probe_window_minutes: int = 10
    ban_minutes: int = 60  # first offense; repeat offenders double, capped at 24h
    strike_ban_threshold: int = 5  # persisted offenses (see Strike) before an IP is permabanned
    # honeypot hits (/.env, /wp-login.php, ...) are PERMANENT bans stored in
    # the banned_ips table; lift them from the admin panel

    @model_validator(mode="before")
    @classmethod
    def _leave_out_rust_only(cls, given: dict) -> dict:
        return {name: value for name, value in given.items() if name not in _RUST_ONLY}

    @field_validator("update_feeds")
    @classmethod
    def _at_least_one_feed(cls, feeds: list[str]) -> list[str]:
        if not feeds:
            raise ValueError("UPDATE_FEEDS is empty: name at least one forge's latest-release URL")
        return feeds

    @field_validator("log_level", mode="before")
    @classmethod
    def _upper_log_level(cls, value: object) -> object:
        return value.strip().upper() if isinstance(value, str) else value

    @field_validator("cf_access_team_domain")
    @classmethod
    def _bare_team_domain(cls, value: str) -> str:
        """Accept the domain pasted with its scheme or a trailing slash."""
        return value.strip().removeprefix("https://").removeprefix("http://").strip("/")

    @field_validator("cf_access_aud")
    @classmethod
    def _trim_aud(cls, value: str) -> str:
        return value.strip()

    @model_validator(mode="after")
    def _cf_access_both_or_neither(self):
        if bool(self.cf_access_team_domain) != bool(self.cf_access_aud):
            raise ValueError("set both CF_ACCESS_TEAM_DOMAIN and CF_ACCESS_AUD, or neither")
        if bool(self.cf_access_phone_client_id) != bool(self.cf_access_phone_client_secret):
            raise ValueError("set both CF_ACCESS_PHONE_CLIENT_ID and CF_ACCESS_PHONE_CLIENT_SECRET, or neither")
        return self

    @field_validator("media_dir", "admin_key_file")
    @classmethod
    def _anchor_to_root(cls, value: str) -> str:
        """A relative MEDIA_DIR or ADMIN_KEY_FILE means "relative to the repo
        root", not to whatever directory the server happened to be launched from."""
        path = Path(value)
        return str(path if path.is_absolute() else (_ROOT / path).resolve())

    def turnstile_site_key_for(self, host: str | None, dev_hostnames: list[str]) -> str:
        return self.dev_turnstile_site_key if host in dev_hostnames else self.prod_turnstile_site_key

    def turnstile_secret_key_for(self, host: str | None, dev_hostnames: list[str]) -> str:
        return self.dev_turnstile_secret_key if host in dev_hostnames else self.prod_turnstile_secret_key


settings = Settings()
