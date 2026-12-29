<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/09 08:05:52.275749
+ Revised: 	2026/12/29 17:45:10.010134
-->

# Environment variables

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · [API reference](api.md) · **Environment variables** · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · [Data safety audit](data-safety-audit.md)

**The Rust server reads only the environment of its process, never a `.env`
file.** Whatever starts it has to put the settings there: on a server, systemd
does it from `/etc/renar/renar.env` ([user guide](user-guide.md)). The Python
server reads `.env` (copy `.env.example` to start) through
`src/renar_backend/config.py`. Where this page says `.env`, read the
environment for the Rust server. Most variables have a safe default, so you
only need to set what you care about; `DATABASE_URL` is the exception and must
always be set.

## Core

| Variable | Default | What it does |
|---|---|---|
| `SECRET_KEY` | dev placeholder | Signs login tokens (JWT). Must be a random value of at least 32 characters in every environment: the server refuses to start with the built-in default, the `.env.example` placeholder or anything shorter, since tokens signed with a known key can be forged (it listens on every interface, dev included). `deploy-prod`, which is only for a server that still runs the Python one, checks its key the same way before it deploys, reading only its length and kind, never the key. |
| `DATABASE_URL` | *(required)* | SQLAlchemy Postgres connection string, e.g. `postgresql+psycopg://user:password@host:5432/renar`. The Rust server uses no TLS with a database on the same computer, and `prefer` with any other, unless `?sslmode=` here or `PGSSLMODE` names a mode: [TLS with the database](user-guide.md#tls-with-the-database). |
| `ACCESS_TOKEN_EXPIRE_MINUTES` | `10080` (7 days) | How long a login session stays valid before the client must log in again. |
| `DB_STATEMENT_TIMEOUT_S` | `30` (at least 1) | Longest a request handler's database statement may run; Postgres cancels it after that and the request answers 503 "The server is busy, please try again" (logged at ERROR). Background jobs (imports, exports, the account purge and the other periodic tasks) have no limit. |
| `DB_IDLE_TRANSACTION_TIMEOUT_S` | `600` (10 minutes; at least 1) | Longest a request handler's transaction may sit idle (open, no statement running); Postgres then ends it, so a transaction a bug left open can't hold a connection and its locks. Higher than the slowest chain of TMDB calls a request makes between two statements. |
| `DB_MAX_CONNECTIONS` | `15` (at least 1) | **Rust server only.** The most connections it keeps to the database. A request holds one while it reads or writes, and waits up to 5 seconds for a free one, so this bounds how many are worked on at once. Raise it with the database's cores and memory, and keep the sum over every copy of the server, plus some for commands and backups, below PostgreSQL's `max_connections`. |
| `CORS_ORIGINS` | `["http://localhost:8550", "http://127.0.0.1:8550"]` | Browser origins allowed to call the API (JSON list). Add your deployed frontend's URL here; the mobile/desktop app isn't a browser so it isn't affected by CORS. |
| `LOG_LEVEL` | `INFO` | Lowest level that reaches the console and the log files: `DEBUG`, `INFO`, `WARNING`, `ERROR` or `CRITICAL` (any case; anything else stops the server). `DEBUG` is verbose only: confirmation codes are never logged, even while `BREVO_API_KEY` is empty. **Stays in `.env`**. |

## External metadata sources

| Variable | Default | What it does |
|---|---|---|
| `TMDB_API_KEY` | empty | Key/token for [TheMovieDB](https://www.themoviedb.org/settings/api) — powers search, trending, posters and episode data for films/TV. Free to obtain; v3 key or v4 read token both work. Without it, `/catalog/*` answers nothing for films and series (books need no key). |
| `TVDB_API_KEY` | empty | Optional. Used as a fallback lookup when matching shows during a TV Time import. |
| `LEAKS_PROXY_URL` | empty | **Rust server only.** The SOCKS5 proxy through which it looks for episodes that got out before their air date, e.g. `socks5h://127.0.0.1:9050`. It must begin with `socks5h://`, so that the proxy resolves the names too; anything else stops the server. Without it nobody is asked: these requests never go directly, and don't use the proxy of `HTTPS_PROXY`. |
| `OPENSUBTITLES_API_KEY` | empty | **Rust server only.** Key of [OpenSubtitles](https://www.opensubtitles.com/en/consumers), whose upload dates show that an episode is out. Without it that service isn't asked. |
| `XREL_ENABLED` | `false` | **Rust server only.** Whether [xREL](https://www.xrel.to) is asked too. It needs no key. Turn it on only once they agree to be asked: OpenSubtitles alone is enough. |

[Open Library](https://openlibrary.org/developers/api), the source of books (`/catalog/*` for books), needs no key and has no
variable: the server identifies itself with `User-Agent: Renar/<version> (+https://renar.breren.com)`, as Open
Library asks API clients to.

Background-task poll intervals (episode check, episode history sync, film
release check, leak check, TMDB metadata resync, strike cleanup) are no longer env vars —
each is independently enabled and scheduled from the admin panel's Periodic
Tasks page (`<ADMIN_PATH>/periodic-tasks`), stored in the database.

## Storage

| Variable | Default | What it does |
|---|---|---|
| `MEDIA_DIR` | `./media` | Root folder for the content-addressed file store (avatars, cached posters/covers). |

## Proxy for outgoing requests (Rust server)

| Variable | Default | What it does |
|---|---|---|
| `HTTPS_PROXY` | unset | The proxy through which the Rust server asks other services over HTTPS (catalogues, mail, Turnstile, the forges), e.g. `http://proxy.example:3128` or `socks5h://127.0.0.1:9050`. |
| `ALL_PROXY` | unset | The same for every address that `HTTPS_PROXY` doesn't cover. |
| `NO_PROXY` | unset | Hosts asked directly all the same, separated by commas. |

They aren't Renar's own: most programs that use the network know them. The updater's question to the server on the same computer never goes through a proxy.

## CAPTCHA

| Variable | Default | What it does |
|---|---|---|
| `PROD_TURNSTILE_SITE_KEY` / `PROD_TURNSTILE_SECRET_KEY` | empty | [Cloudflare Turnstile](https://dash.cloudflare.com/?to=/:account/turnstile) keys, checked on `/auth/register`. Leaving both empty with the switch below on refuses registrations with 503 (the check is never skipped silently), except a request to this machine from this machine (`Host` localhost, 127.0.0.1 or ::1 and a loopback socket peer), which skips the check with a warning so a local dev setup registers without keys; switch Turnstile off to run without keys anywhere else. The on/off switch itself is `SiteSettings.turnstile_enabled` (admin panel, seeded from `TURNSTILE_ENABLED`, default `true`) — disabling it falls back to IP rate-limiting only, no keys needed. **Stays in `.env`** (real secrets). |
| `DEV_TURNSTILE_SITE_KEY` / `DEV_TURNSTILE_SECRET_KEY` | empty | Second Turnstile widget, used instead of the `PROD_TURNSTILE_*` pair for any request whose `Host` header matches the admin panel's "Turnstile dev hostnames" field (`SiteSettings.turnstile_dev_hostnames`, Registration section — **seeded** from `TURNSTILE_DEV_HOSTNAMES` here, live value owned by the admin panel from first read onward, same as `exempt_ips`) and which comes from this machine (a loopback socket peer). Decided purely from the incoming request (`Settings.turnstile_site_key_for`/`turnstile_secret_key_for` in `config.py`) — no client-sent flag, nothing to remember to flip; any other request always gets the prod pair. **Stays in `.env`**. |
| `TURNSTILE_DEV_HOSTNAMES` | `[]` | **Seed default only.** Live value in `site_settings.turnstile_dev_hostnames`, editable from `{ADMIN_PATH}/settings` (a tag-input, like Exempt IPs) — JSON list here, comma-separated there. Hostnames must exactly match the request's `Host` header, no scheme/port — e.g. `["api.dev.renar.app"]`; the admin panel refuses anything that isn't a bare host name (422). |

## Email

| Variable | Default | What it does |
|---|---|---|
| `BREVO_API_KEY` | empty | API key for [Brevo](https://www.brevo.com) transactional email, used to send registration/email-change confirmation codes. Empty means no mail is sent and no code is logged; the log says e-mail sending is not configured. Safe to leave unset until a verified sending domain is ready. **Stays in `.env`** (a real secret, not runtime-tunable). |

Sender name/address, confirmation-code lifetime, the login grace period, and
the unconfirmed-account cleanup age are **seed defaults only** — see
[anti-abuse.md — DB-backed settings](anti-abuse.md#db-backed-runtime-settings)
for how that seeding works. All five live in `site_settings` from first boot
onward and are edited from `{ADMIN_PATH}/settings`, not `.env`.

| Variable | Default | What it does |
|---|---|---|
| `EMAIL_SENDER_ADDRESS` | `noreply@renar.app` | **Seed default only.** `From` address. |
| `EMAIL_SENDER_NAME` | `Renar` | **Seed default only.** `From` name. |
| `CONFIRMATION_CODE_TTL_MINUTES` | `15` | **Seed default only.** How long a code stays valid. |
| `EMAIL_CONFIRMATION_GRACE_DAYS` | `7` | **Seed default only.** Days before an unconfirmed account is blocked at login. |
| `UNCONFIRMED_ACCOUNT_CLEANUP_DAYS` | `14` | **Seed default only.** Days before an unconfirmed account is deleted. |

## Admin panel

| Variable | Default | What it does |
|---|---|---|
| `ADMIN_USERNAME` / `ADMIN_PASSWORD_HASH` / `ADMIN_PASSWORD` / `ADMIN_TOTP_SECRET` | — | **Removed.** The retired shared admin login. Only renar accounts granted a role (`sudo renar admin-grant <username> admin`) sign in, each with its own authenticator. Any of these lines stops the server at start-up: with no admin account yet, the message says to grant one first; then delete the lines. The commands still load with them, so the grant can be done before. |
| `ADMIN_API_TOKEN` | empty | Bearer token for the admin routes a script calls (the APK upload and delete renar-frontend's `uv run build apk --split --publish` uses), since a script can't type an authenticator code. Empty means no token is accepted. Generate with `python -c "import secrets; print(secrets.token_urlsafe(32))"`. **Stays in `.env`**. |
| `ADMIN_KEY_FILE` | `admin.key` | The 32-byte key that encrypts every account's authenticator secret (AES-256-GCM, `users/admin_crypto.py`), kept outside the database so a dump alone can't make codes. Relative paths are next to `.env`. Created on first use with mode 0600; if encrypted secrets exist and the file is missing, the server refuses with an error naming it instead of making a new key. Back it up apart from the database. Older releases reject unknown `.env` keys, so set it only after updating. **Stays in `.env`**. |
| `ADMIN_PATH` | `/admin` | URL the admin panel is served at. Renaming it to something unguessable (e.g. `/nimda`, `/panel-x7k2`) is the main defense for this endpoint — see below, the *default* `/admin` path then automatically becomes a honeypot that permabans anyone who requests it. |
| `CF_ACCESS_TEAM_DOMAIN` | empty | Cloudflare Zero Trust team domain, e.g. `renar.cloudflareaccess.com` (Zero Trust → Settings → Custom Pages shows it). With `CF_ACCESS_AUD`, turns on the check that every request under `ADMIN_PATH` carries Cloudflare Access's signed header; without a valid one the answer is a 404. Empty on dev. Set both or neither: one alone stops the server at boot. |
| `CF_ACCESS_AUD` | empty | The Access application's Audience (AUD) tag: Zero Trust → Access → Applications → the application → Overview. Empty on dev. |
| `CF_ACCESS_PHONE_CLIENT_ID` / `CF_ACCESS_PHONE_CLIENT_SECRET` | empty | The Cloudflare Access service token the paired phones use (`renar-admin-phone`, Access → Service credentials), put in the pairing QR code so the admin app gets through Access; the phone's own key is still needed to sign in. Empty on dev. Set both or neither: one alone stops the server at boot. Older releases reject unknown `.env` keys, so set them only after updating. **Stays in `.env`**. |
| `UPDATE_FEEDS` | GitHub's and GitLab's latest-release URLs for renar-backend | JSON list of "latest release" URLs the admin panel's Server Update page reads, in both update modes, and the Rust server's updater: GitHub's `/repos/<owner>/<repo>/releases/latest` (a Forgejo server's `/api/v1/repos/<owner>/<repo>/releases/latest` has the same shape) and GitLab's `/api/v4/projects/<owner>%2F<repo>/releases/permalink/latest`. Every feed is asked; one that fails is left out with a WARNING, and when two name different newest tags nothing is offered. The first answering feed's release is used. An empty list stops the server at start-up. Point it at a fork's releases to follow that fork. |
| `SERVER_HOST` | `0.0.0.0` | **Rust server only.** The address it listens on: an IP address, `0.0.0.0` for every interface. The systemd unit sets `127.0.0.1` unless this is set. Its updater asks there whether a new version answers, so set it here and not with `--host`. |
| `SERVER_PORT` | `8000` | **Rust server only.** The port it listens on, for its updater too, as `SERVER_HOST`. |
| `SERVER_MAX_CONNECTIONS` | `2000` (at least 1) | **Rust server only.** The most callers connected at once; more are refused. An open app holds one or two, for its live events and what it asks. Size it by the server's memory, and let the service open more files than this: the systemd unit allows 8,192 (`LimitNOFILE`). One address still gets 200. |
| `UPDATE_DIR` | `/var/lib/renar-update` | **Rust server only.** The folder where its panel leaves a request to update and `renar-server update` says how it went. Without an `asked` folder in it, the panel says that the server has no updater. The systemd units name this place too: change both or neither. |
| `UPDATE_RELEASE_URL` | *(empty)* | Replaced by `UPDATE_FEEDS`. Still accepted so an old `.env` starts, but ignored: the update check logs a WARNING while it is set. Remove it. |
| `INTERNAL_SERVICE_SECRET` | empty | Shared secret for `/svc/bans` (see [anti-abuse.md](anti-abuse.md#sharing-bans-with-the-frontend)), which lets the renar-frontend web server's own anti-abuse guard read and add to this server's `banned_ips` table. Empty means the endpoints stay 404 to everyone, same posture as an unset admin panel. Put the same value in the frontend's `.env` as `RENAR_INTERNAL_SECRET` (the name the frontend reads). |

## Anti-abuse

See [anti-abuse.md](anti-abuse.md) for the full explanation of *why* these
values are what they are.  Most of the tunables below **have moved to the
database** (see [anti-abuse.md — DB-backed settings](anti-abuse.md#db-backed-runtime-settings))
and are now controlled from the admin panel at `{ADMIN_PATH}/settings` without
a restart.  The `.env` values in this section are only used as **seed defaults**
when the `site_settings` row is first created (i.e. on a fresh deployment); from
that point on the database owns them.  Quick reference:

| Variable | Default | What it does |
|---|---|---|
| `ABUSE_GUARD_ENABLED` | `true` | Master switch for all rate limiting/banning. Tests turn it off since test traffic all comes from one IP. **Stays in `.env`** (infrastructure flag, not runtime-tunable). |
| `ENABLE_DOCS` | `false` | **Python server only**; the Rust server has no such pages and ignores it. Serves `/docs` and `/openapi.json` when `true`. Leave off in any internet-facing deployment — it hands a full API map to scanners. **Stays in `.env`**. |
| `REGISTRATION_OPEN` | `true` | **Seed default only.** The live value is in `site_settings.registration_open`, editable from `{ADMIN_PATH}/settings`. |
| `TRUST_PROXY_HEADERS` | `false` | **Seed default only.** Live value in `site_settings`, editable from `{ADMIN_PATH}/settings`. Set `true` **only** when Cloudflare calls the server directly: a proxy on the same computer (nginx, Caddy) is believed without it, and one on another computer never. It makes the app trust `X-Forwarded-For` for the real client IP and `X-Forwarded-Proto` for the scheme the browser used (the admin panel's origin check and its cookies' `Secure` flag). Leave `false` otherwise; that header is client-controlled and trusting it without a proxy lets anyone spoof their IP to dodge rate limits — the same caution applies whether it's set here or flipped in the panel. Even when `true`, the header counts only from a trusted peer (Cloudflare's ranges or loopback, `users/proxy_networks.py`). |
| `EXEMPT_IPS` | `["127.0.0.1", "::1"]` | **Seed default only.** Live value in `site_settings`, editable from `{ADMIN_PATH}/settings` as a comma-separated list. IPs that skip rate limiting/banning entirely — for monitoring or local tooling only, never a shared/public IP. The Rust server keeps each address in its usual form and doesn't start when one is no IP address; an update says so before it stops the server. |
| `RATE_LIMIT_PER_MINUTE` | `600` | **Seed default only.** Live value in `site_settings`. |
| `FLOOD_BAN_PER_MINUTE` | `2000` | **Seed default only.** Live value in `site_settings`. |
| `AUTH_RATE_LIMIT_PER_MINUTE` | `30` | **Seed default only.** Live value in `site_settings`. |
| `REGISTER_PER_HOUR_PER_IP` | `20` | **Seed default only.** Live value in `site_settings`. |
| `USERNAME_CHECK_PER_MINUTE` | `60` | Live username checks per IP per minute (`GET /auth/username-available`). **Seed default only.** Live value in `site_settings`. |
| `LOGIN_BACKOFF_THRESHOLD` | `5` | **Seed default only.** Live value in `site_settings`. |
| `LOGIN_BACKOFF_ACCOUNT_THRESHOLD` | `30` | **Seed default only.** Live value in `site_settings`. |
| `LOGIN_BACKOFF_MINUTES` | `15` | **Seed default only.** Live value in `site_settings`. |
| `PROBE_BAN_THRESHOLD` | `12` | **Seed default only.** Live value in `site_settings`. |
| `PROBE_WINDOW_MINUTES` | `10` | **Seed default only.** Live value in `site_settings`. |
| `BAN_MINUTES` | `60` | **Seed default only.** Live value in `site_settings`. |
| `STRIKE_BAN_THRESHOLD` | `5` | **Seed default only.** Live value in `site_settings`. |
| `TMDB_DB_CACHE_HOURS` | `24` | **Seed default only.** Live value in `site_settings.tmdb_db_cache_hours`, editable from `{ADMIN_PATH}/settings`. How long a persisted TMDB payload (details/season/credits of a tracked title, stored in the `tmdb_cache` table) is served without re-contacting TMDB. Older copies refresh on access and are served stale only while TMDB is unreachable. |

## Read from the process environment

Read by the server process from its own environment (the shell or the systemd unit), not from `.env`.

| Variable | Default | What it does |
|---|---|---|
| `NO_COLOR` | unset | Set to anything, the console log has no colors even on a terminal (the [no-color.org](https://no-color.org) convention). |
| `UV` | unset | Path of the `uv` program the one-click update runs; unset, the `uv` on `PATH`. |

## Operator tools

Read from the shell that runs the command, never from `.env`, and the server itself never reads them.

| Variable | Default | What it does |
|---|---|---|
| `RENAR_PROD_HOST` | `renar-prod` | SSH host `deploy-prod` deploys to. `--host` overrides it for one run. The default is a `~/.ssh/config` alias, so no address lives in the repo. |
| `RENAR_BACKUP_HOST` | `renar-prod` | SSH host `backup-pull` copies from. `--host` overrides it for one run. |

## Test-only

Read by the test suite and the integration test server (`_test_server.py`). Never set these in production.

| Variable | Default | What it does |
|---|---|---|
| `RENAR_TEST_DATABASE_URL` | `postgresql+psycopg://reska:reska@127.0.0.1:5432/reska` | The Postgres the tests use (`tests/conftest.py` and `_test_server.py`). Each run makes its own schema there and drops it afterwards. Set it to point the suite at another database. |
| `ITEST_FAKE_TMDB` | unset | `1` gives the integration test server a fake TMDB key and the fake catalog (`_test_tmdb.py`), so no TMDB call is made. Unset, the server has no TMDB key. |
| `ITEST_ADMIN_API_TOKEN` | unset | A throwaway bearer token the test server sets as `ADMIN_API_TOKEN`, for the tests of the app-release upload. Never a real token. |
| `UPDATE_SNAPSHOTS` | unset | `1` rewrites the API shape snapshots in `tests/snapshots/` instead of comparing with them (`tests/test_snapshot.py`); review the diff. |
| `UPDATE_GOLDEN` | unset | `1` rewrites the library golden file instead of comparing with it (`tests/test_library_golden.py`); review the diff. |
| `FAKE_UV_RECORD`, `FAKE_UV_FAIL` | unset | Set by the self-update tests for their fake `uv`: where it records its calls, and which call fails. |

## Notes

- JSON-list variables (`CORS_ORIGINS`, `EXEMPT_IPS`) must be valid JSON, e.g. `CORS_ORIGINS=["https://app.example.com"]`.
- Lines starting with `#` in `.env` are comments and are ignored.
- Changing a value requires restarting the process. Both servers read their
  settings once, at the start: the Rust server from its process environment
  only, the Python one from the environment and `.env`.
