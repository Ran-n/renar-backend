<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/07 13:28:52.145659
+ Revised: 	2026/12/09 08:22:25.843252
-->

# Renar Backend

FastAPI backend for Renar — your personal media tracker (films and TV shows).

## Setup (uses [uv](https://docs.astral.sh/uv/))

```powershell
uv sync
copy .env.example .env   # then edit SECRET_KEY
```

## Run

```powershell
uv run alembic upgrade head   # apply database migrations (first run and after every pull)
uv run be                     # uvicorn with auto-reload, HTTPS when certs/ has a cert
```

### Updating the server

The admin panel's **Server Update** page (`<ADMIN_PATH>/update`) shows the
running version and what's newer, and its **Update** button installs it.
Every page load checks again; **Check now** re-runs the check on demand
(it reads **Retry** after a failed lookup), and *Checked* shows when the
last check ran, in your own time zone.
The source depends on the project directory:

- **Git checkout** (`.git` present, e.g. the dev PC): the newer commits on
  `origin/master`. The update stages the new `pyproject.toml`, `uv.lock`
  and `alembic/`, runs `uv sync --locked` and `alembic upgrade head`, then
  fast-forwards the checkout. Rollback is `git reset --hard` to the old
  commit, so the button only works on `master` with no uncommitted changes
  and no unpushed commits, and `git fetch` has to work.
- **Anything else** (a tarball deploy, e.g. prod): the latest release from
  `UPDATE_RELEASE_URL` (GitHub's releases by default) and its notes. The
  update first checks the release's `.tar.gz.minisig` (signed with this
  project's release key, stating the version, the file and its BLAKE3 sum),
  then downloads `renar_backend-<version>.tar.gz`, checks it against that
  signature and the `.tar.gz.b3` BLAKE3 sum next to it and unpacks it into
  `.self-update/stage`. It then moves the new `pyproject.toml`, `uv.lock`,
  `alembic/` and the rest into place, syncs, migrates, and finally swaps
  `src/`. Rollback moves the old files back from `.self-update/previous`,
  where they also stay after a success until the next update. The release
  needs all three assets: one without a valid signature shows "Blocked: the
  release isn't signed with this server's key". The first signed release goes
  to prod by hand with `uv run deploy-prod`, since older versions don't check
  signatures.

Either way uvicorn's reloader picks up the new code; the server process is
never stopped, so this works the same under systemd or a console. `.env`,
`media/`, `logs/`, `certs/` and `.venv/` are never touched. If any step
fails, or the new code doesn't come up within 2 minutes, it rolls back
(migration downgraded, old files back, `uv sync`) and the page says so,
with the log path (`logs/self-update-<timestamp>.log`).

The button is also disabled, with the reason, unless the server runs under
`uv run be` and no other update is running. The whole project directory
must be writable by the server's user (under systemd with
`ProtectSystem=strict`, `ReadWritePaths=` must cover it, not only `media/`
and `logs/`). A migration must not import app code (it runs before the code
swap). On Windows, `uv sync` can't replace a compiled package the running
server has loaded; such an update rolls back and has to be done by hand.

By hand, from a git checkout:

```powershell
git pull --ff-only origin master
uv sync --locked              # --no-dev on prod
uv run alembic upgrade head
# uv run be reloads by itself; otherwise restart it
```

By hand to prod, when the button can't do it (for example a release that
changes `.env`), from this checkout on the build PC:

```powershell
uv run deploy-prod v1.2.3 --check   # read-only: the tag, prod's health and DB ownership
uv run deploy-prod v1.2.3
```

It backs up the database and code to `/root/renar-backups/`, unpacks the
tagged release beside the project, then stops the service, swaps the files,
runs `uv sync --no-dev --locked` and `alembic upgrade head`, starts it and
waits up to 2 minutes for `GET /` to report the new version. A failure
or Ctrl+C after the stop rolls back (stop, downgrade, old code from the
backup, sync, start). It exits 0 when deployed, 1 when prod was left on or put back on
the old version, and 2 when the rollback failed too. It only deploys a release newer than
the one prod runs: going back is a restore from the backups, not a deploy. The host is the SSH
alias `renar-prod` (`--host` or `RENAR_PROD_HOST`). Never unpack files
under the running server: its reloader restarts mid-install and crashes.

### Releases and their signature

A release attaches `renar_backend-<version>.tar.gz` (from `uv build
--sdist`), its `.b3` (`b3sum`) and its `.minisig` on GitHub, GitLab and
Codeberg. Sign from the release's checkout; the signing key is decrypted in
memory only:

```bash
uv build --sdist
gpg --batch -q -d ~/.release-keys/renar-backend-release-signing.key.gpg | uv run renar-backend-sign sign - dist/renar_backend-<version>.tar.gz
uv run renar-backend-sign verify dist/renar_backend-<version>.tar.gz
# another maintainer, from KeePass:
keepassxc-cli show -s -a Password <db> "renar-backend release signing" | uv run renar-backend-sign sign - dist/renar_backend-<version>.tar.gz
```

**Check a download** with
`minisign -Vm renar_backend-<version>.tar.gz -P <key>` (the `.minisig` next
to it). The release public keys, signing key first (the second, kept only
offline, signs a key rotation):

```
RWTAcOZEC+huyKZs2t/qdB0c/ICCnEtyVUEhmq03hy20bk3AUAlBTrX3
RWSdWd9Evx6J7NrIz0fL6K5FDbtgwzDmNkU/JlH3j35T4Qi+w/Ems1ID
```

Before anything changes, the preflight reads only the length and kind of
`SECRET_KEY` in prod's `.env` (never the key) and stops a deploy whose key
the server would refuse at start-up: a placeholder prefix, or fewer than 32
characters (`secret_key.py`). A rollback whose database downgrade refuses
(migration `e8a69e2d19d3` won't narrow `users.total_watch_minutes` while a
total is above 2147483647) stops with prod down and prints the steps to finish
by hand: restore the old code from the backup, `uv sync`, start the service,
and check `GET /` reports the old version. The database stays on the newer
schema, which the old code runs on, since the column is `bigint` and reads as
an integer.

Every migration first checks that the role running it owns every table,
sequence, view, function and type in the schema; if not, it stops before
changing anything and prints the `ALTER ... OWNER TO` statements to run as
a superuser.

### Backups

Prod dumps its database every night at 03:30 UTC: `renar-backup.timer`
runs `/usr/local/bin/renar-backup` (source: `scripts/backup/`), which writes
`/var/backups/renar/renar-<date>.dump` (`pg_dump -F c`) with a BLAKE3
`.b3` beside it and keeps 14 days. The build PC holds the off-host copy: the
scheduled task **Renar prod backup pull** runs `uv run backup-pull --dest <folder>`
(default `~/backups/renar-prod`) daily at 09:00, or at the next start if the
PC was off. It copies each new dump (refused unless its BLAKE3 matches),
mirrors `media/` into `media/`, moves images deleted on prod into
`media-deleted/<date>/`, and prunes both after 14 days. It fails and prunes
nothing when prod's newest dump is over 2 days old, and sets no image aside
when more than half of them are gone from prod at once. If such a mass
deletion was real, move the local `media/` away and run it again. It reaches the VPS
through the SSH alias `renar-prod` in `~/.ssh/config` (override with
`--host` or `RENAR_BACKUP_HOST`), and logs to `backup-pull.log` in the
destination. A call to the VPS that hasn't finished in 5 minutes (30 for a dump)
is ended, and a failed pull is tried once more a minute later.

Install or update the VPS side from the repo root:

```bash
scp scripts/backup/renar-backup renar-prod:/usr/local/bin/
scp scripts/backup/renar-backup.{service,timer} renar-prod:/etc/systemd/system/
ssh renar-prod 'chmod 755 /usr/local/bin/renar-backup; systemctl daemon-reload; systemctl enable --now renar-backup.timer'
```

Check it: `systemctl list-timers renar-backup.timer` shows the next run, and a
failed run shows in `systemctl --failed`; on the PC, the task's *Last Run
Result* is 0 and `backup-pull.log` ends with `backup-pull done`.

Restore a dump (into a scratch database first, then swap it in once it looks
right):

```bash
sudo -u postgres createdb renar_restore
sudo -u postgres pg_restore --no-owner --no-privileges -d renar_restore /var/backups/renar/renar-<date>.dump
# compare, e.g. SELECT count(*) FROM users; in both, then stop renar-backend,
# rename the databases, reassign ownership to the renar role and start it again
```

For a dump from the PC, `scp` it to the VPS first; restore the images with
`scp -r` of the matching `media/` folders into `/opt/renar-backend/media`
(owner `renar`).

## HTTPS

Local development runs over plain HTTP (traffic never leaves the machine /
home network). For TLS, uvicorn supports it natively — no proxy needed:

```powershell
uv run uvicorn renar_backend.main:asgi_app --ssl-keyfile key.pem --ssl-certfile cert.pem
```

A public deployment should get certificates from the platform or Let's Encrypt.

## Docs

See [docs/](docs/) for a full explanation of every `.env` setting, how the
anti-abuse (rate limiting / banning) system works, and the reasoning behind
the data model and other non-obvious architecture choices.

## Changing the schema

Edit `src/renar_backend/models.py`, then:

```powershell
uv run alembic revision --autogenerate -m "describe the change"
# review the generated file in alembic/versions/ before applying!
uv run alembic upgrade head
```

A migration never imports `renar_backend`: copy any SQL it needs into the
file. When trigger SQL in `db_triggers.py` changes, add a migration that
applies the new version. `tests/test_migrations.py` replays every
migration on an empty schema and fails if the result differs from the
models or from the triggers `create_all()` installs.

API docs: http://127.0.0.1:8000/docs

## Endpoints

- `GET /app-releases/latest?platform=android-<abi>` — unauthenticated; newest
  APK for that ABI (`version`, `size_bytes`, `sha256`, `blake3`, `notes`,
  `signature` (null when none was uploaded: the app refuses such a release), `download_url`), 404 when none, 422 for an unknown platform
- `GET /app-releases/{id}/download` — unauthenticated; the APK, named
  `renar-<version>-<abi>.apk`
- `GET /auth/registration-status` — unauthenticated; returns `registration_open` and
  `invite_only` so the signup screen can render the invite-code field before submission
- `POST /auth/register` — create account; needs `accepts_terms: true`, 422
  without it (also accepts `invite_code` when
  `site_settings.invite_only` is `true`)
- `POST /auth/login` — get JWT token (form fields: username, password; username also accepts email)
- `GET /auth/me` — current user; `DELETE /auth/me` — delete account (cleans up all data)
- `PATCH /auth/profile` — update username / email / language / avatar; also sets
  `show_original_titles`, home screen preferences (`home_hero_enabled`,
  `home_on_launch`, `home_progress_style`), and — with active premium —
  profile background image and UI theme (gruvbox is free; all other themes
  require a subscription); also sets `has_seen_welcome`
- `POST /auth/change_password` — change password
- `GET /media` — list your items (filters: `media_type`, `status_filter`,
  `search`, `favorites_only`; `limit`/`offset` for pagination, `limit`
  capped at 60 per page for free accounts and 240 for premium ones, with the
  size used in the `X-Page-Size` header; optional `lang`
  returns localized title display names from cached TMDB translations,
  warming missing translations in the background)
- `POST /media` — save a film / tv_show item
- `GET /media/{id}` / `PATCH /media/{id}` / `DELETE /media/{id}`
- `GET /media/ratings?tmdb_id=...|title=...` — community average rating for a title
- `POST /media/ratings/batch` — community average rating for up to 100 tmdb_ids at once
  (Explore's result grid, one request per page instead of one per card)
- `POST /media/{id}/rewatch` / `POST /media/{id}/undo-rewatch` — log or undo the
  latest rewatch of a whole item or one episode
- `PATCH /media/{id}/watch-date` — set or correct the date of a first watch: `{season, episode, watched_at, utc_offset_minutes}`; without season and episode, a film's newest watch. 404 when not watched, 422 for a date that can't be a watch (no time zone, before 1900, more than 5 minutes ahead, or out of order with rewatches)
- `PATCH /media/{id}/rewatch-events/{event_id}/date` — set the date of one watch: `{watched_at, utc_offset_minutes}`
- `PUT /media/{id}/watch-place` — where an episode's first watch (or, without season and episode, a film's newest watch) happened: `{season, episode, place, provider_id}`; `place` is `streaming`, `cinema`, `tv`, `disc`, `file`, `other` or null; `provider_id` (a service from `GET /streaming/providers`) only with `streaming`. 404 when not watched, 422 for a streaming place without a known service, a show without an episode, or a service with another place
- `PUT /media/{id}/rewatch-events/{event_id}/place` — the same for one watch-through: `{place, provider_id}`
- `GET /streaming/providers` — the streaming services TMDB lists, `[{id, name, logo_url}]`, merged from its movie and TV lists and kept 24 hours; with TMDB down, the stored services, else 502
- `PUT /media/{id}/episodes/{season}/{episode}`, `POST /media/{id}/episodes/bulk` and `POST /media/{id}/rewatch` take an optional `watched_at` (with `utc_offset_minutes`); on an episode already watched, `PUT` ignores it
- `GET /media/{id}/status-history` — every status the title has had, newest first, with the moment each was set (`changed_at`, null when unknown; `limit`, `offset`)
- `GET /media/{id}/rewatch-events` / `DELETE /media/{id}/rewatch-events/{event_id}`
  — list individual rewatch events (newest first) or remove one specific event
- `PUT /media/{id}/poster` / `DELETE /media/{id}/poster` — premium: set a custom
  poster (TMDB alternate or upload) on one owned entry, or clear it back to default
  (clearing needs no premium)
- `PUT /media/{id}/backdrop` / `DELETE /media/{id}/backdrop` — premium: same as
  above for the landscape backdrop/banner image; clearing needs no premium
- `PUT /media/{id}/episodes/{season}/{episode}/still` /
  `DELETE /media/{id}/episodes/{season}/{episode}/still` — premium: per-episode
  custom still override; same shape as the item-level poster/backdrop
- `GET /tmdb/search?query=...&media_type=film|tv_show` — TMDB proxy for auto-filling
  titles, years and posters (requires `TMDB_API_KEY` in `.env`; free key from
  https://www.themoviedb.org/settings/api — v3 key or v4 read token both work)
- `GET /tmdb/trending?media_type=...` / `GET /tmdb/popular?media_type=...` — Explore feeds
- `GET /tmdb/details?media_type=...&tmdb_id=...` — runtime, episode count, genres
- `GET /tmdb/season?tmdb_id=...&season_number=...` — episode list for a season
- `GET /tmdb/posters?media_type=...&tmdb_id=...` — official alternate posters
  (curated source for the premium poster picker grid)
- `GET /tmdb/credits?media_type=...&tmdb_id=...` — cast/crew for a title
- `GET /tmdb/image/{size}/{filename}` — TMDB poster proxy served from our origin
- `GET /stats` — watch time, films/episodes watched, shows completed, favorites, top genres; `utc_offset` (minutes east of UTC, default 0) is the caller's clock for watches without their own. Watch requests may send `X-UTC-Offset: <minutes>` so each watch keeps its local day (see design-decisions.md, "Each watch keeps the clock it was made on").
- `GET /stats/ranking/metrics` — premium: list of available leaderboard metrics
- `GET /stats/ranking?metric=...` — premium: percentile rank on one metric
  (defaults to the metric the user ranks best on)
- `GET/PUT/POST /media/{id}/episodes...` — per-episode watched/rating tracking
  (`PUT .../episodes/{season}/{episode}`, `POST .../episodes/bulk`); responses include
  overall grade, episode average and combined score, plus `season_completed`
  when the write just finished a season
- `PUT/DELETE /media/{id}/seasons/{season}/rating` — grade (1-100) for a season;
  only once every aired episode of it is watched (409 otherwise)
- `GET /media/episode-ratings/show?tmdb_id=...` — community average of every
  rated episode of a show, in one call
- `GET /diary?page=&page_size=&type=film|episode&from=&to=&utc_offset=&utc_offset_to=` — the
  account's watch log, newest first: one dated row per watched episode or
  completed film. `from`/`to` are UTC days unless `utc_offset` (minutes east
  of UTC, at the start of `from`; `utc_offset_to` at the end of `to`) gives
  the caller's own
- `GET /users/search`, `GET /users/{id}[/followers|/following|/media]`,
  `POST/DELETE /users/{id}/follow`, `GET /feed` — social graph and activity feed
  (`/media` and `/feed` page with `offset`: 100 and 50 entries a page). A banned
  account's profile and sub-endpoints answer `410 Gone` ("This account is suspended"),
  and it is left out of search, the feed, follower and following lists
- `POST/DELETE /users/{id}/block`, `GET /users/blocked` — block a user (neither
  side sees the other's comments, reviews, profile or library, and a blocked
  profile answers 404 like a missing one), undo it, and list your own blocks
- `POST/DELETE /users/{id}/report`, `POST/DELETE /media/reviews/{id}/report` —
  report a profile or a review to the moderators (optional `reason`), or take
  the report back; `reported_by_me` on the profile and review responses
- `GET/POST /comments`, `DELETE /comments/{id}`, `POST/DELETE /comments/{id}/like`,
  `POST/DELETE /comments/{id}/report` — comments (global per title via TMDB id)
  with likes, nested replies and retractable reports; a reply's title/season/episode
  scope is resolved from its thread root, not stored per-reply. `GET /comments`
  takes `sort=desc|asc` (newest or oldest thread first; default `desc`) and
  `offset` (100 top-level comments a page, their replies included)
- `POST/DELETE /media/reviews/{id}/like` and `.../dislike` — like or dislike a
  review; a user holds at most one of the two per review
- `GET /favicon.ico` — the renar icon, for the browser tab on the API root and
  the admin panel
- `GET /premium/palette` — suggested color swatches for every premium color picker
  (not an enforced allowlist — any well-formed hex is accepted)
- `PATCH /premium/style` — premium: set avatar ring color / username color /
  Home season & series progress colors / per-tier Upcoming countdown-pill colors
  (`countdown_colors`, keyed `urgent`/`soon`/`later`/`past`) / per-status Library
  colors (explicit null clears one; `countdown_colors` and `status_colors` merge
  per-key)
- `POST/DELETE /premium/verification-request` — request or withdraw the verified-badge
  request (withdrawal needs no active premium; granting is admin-only, see below)
- `GET /notifications` (+ `/unread_count`, `POST /{id}/read`, `POST /read_all`,
  `DELETE /{id}`, `POST /check_now`) — new-episode notifications for tracked shows,
  newest first, 50 a page (`offset` for older ones)
- `GET /events` — server-sent events for the caller's other sessions; the
  token is checked again every 5 minutes, at most 10 streams per account
- `GET /upcoming` (+ `/history`) — countdown feed: next episodes and film premieres
  for tracked titles, plus a history of past ones
- `POST /import/tvtime` + `GET /import/tvtime/status` — import a TV Time GDPR export zip
  (runs in the background; the status endpoint reports progress)
- `GET /images/{hash}` — content-addressed stored files (avatars, profile
  backgrounds, custom posters, custom backdrops, episode stills)
- `GET/POST /svc/bans`, `POST /svc/strikes` — machine-to-machine, guarded by
  `INTERNAL_SERVICE_SECRET` (not the admin session): lets the frontend's own
  web-server anti-abuse guard share this server's persisted ban/strike state
  (see [docs/anti-abuse.md](docs/anti-abuse.md)); deliberately not under `/internal/`,
  which is honeypot bait
- `GET /admin` — HTML admin panel behind a login page (password, then the
  authenticator code on a second page, then an 8-hour session cookie; Log out
  on every page);
  returns 503 until an account is granted a role with `uv run admin-grant`
  (see [Setting up admin sign-in](#setting-up-admin-sign-in)).
  Tiles:
  - **User manager** (`/users`) — per-user usage stats (logins, requests, last
    login/active), ban/unban, delete. Clicking a username opens a **detail page**
    (`/users/{id}`) with account actions (edit username/email, set a new password,
    ban, delete, grant/revoke premium days, verify/unverify —
    `POST /users/{id}/edit`, `/password`, `/premium`, `/premium/revoke`, `/verify`,
    `/unverify`), inline-SVG per-day charts
    (requests / connections / watches / comments / library-adds over 30 days, with
    hover tooltips showing each day's value), and library breakdowns by type and
    status. The requests-per-day chart links to a full per-endpoint breakdown
    (`/users/{id}/endpoints`); each library breakdown row drills into the titles
    behind it (`/users/{id}/library`); each endpoint into its site-wide callers.
  - **Usage & analytics** (`/usage`) — site-wide **requests-by-endpoint** graph
    (populated by `UsageTrackingMiddleware`, keyed by route template so cardinality
    is bounded), plus connections- and signups-per-day. Each endpoint drills into
    its callers (`/usage/endpoint?method=&path=`), which link back to user pages.
  - **Comment manager** (`/comments?user_id=...`) — full comment text with
    per-comment delete (a reason from the Terms is required) and "Dismiss
    reports" on reported ones.
  - **Moderation Decisions** (`/decisions`) — every removal and restriction
    with its reason, whether it followed a report, and whether the
    statement-of-reasons e-mail reached the user ("Send again" when it
    didn't); kept until 6 months after the measure ends. See
    [anti-abuse.md](docs/anti-abuse.md#moderation-by-people).
  - **Banned IPs** (`/bans`) — review and lift honeypot bans.
  - **Site Settings** (`/settings`) — toggle registration open/invite-only and tune
    all anti-abuse limits (rate limits, flood threshold, login backoff, probe
    detection, ban duration/escalation, and periodic task toggles) without a restart.
    Its **About** card at the bottom shows the version and build, the author, the
    publisher Breren with its logo, the license (readable in place), every
    runtime package with its license, and a link to report a problem.
  - **Invite Codes** (`/invites`) — generate random 32-char invite codes with
    configurable max-uses (single/5/10/25/unlimited/custom) and optional expiry;
    revoke active codes on-page.
  - **Server Update** (`/update`) — one-click update (git checkout:
    `origin/master`; otherwise the latest release tarball, BLAKE3-checked)
    with automatic rollback, see [Updating the server](#updating-the-server).
  - **App Releases** (`/app-releases`) — every uploaded Android APK per ABI,
    newest first, with a Latest pill and a delete button. Uploads come from
    renar-frontend's `uv run build apk --split --publish`, which calls
    `POST <ADMIN_PATH>/app-releases` (multipart `file`, `platform`, `version`,
    optional `notes` and `signature` (at most 2048 characters, kept as sent); 201 new, 200 identical re-upload
    (a missing signature is filled in, a stored one is kept), 409 same version with
    different bytes, 413 over 200 MiB, 422 not an APK).

#### Setting up admin sign-in

Only renar accounts with a role sign in; there is no shared login in `.env`.
On the server host (over SSH on prod):

1. Register an account in the app (or use yours), or make one on the server
   with `uv run user-create <username> <email>`, then
   `uv run admin-grant <username> admin`.
2. Sign in at `<ADMIN_PATH>/login` with that username and password. Every
   admin needs an authenticator: the first time, the next page sets one
   up: scan the QR
   code with an authenticator app (Aegis, Google Authenticator, 1Password, …)
   and type the code it shows. It then shows ten one-time recovery codes
   once; save them. From then on, the page after the password asks for
   the authenticator code (or one recovery code), within ten minutes.
3. For `--publish` uploads, also set `ADMIN_API_TOKEN` (see
   [docs/environment-variables.md](docs/environment-variables.md#admin-panel)).

`uv run user-create <username> <email>` makes an account from the server
shell, with the register form's rules (name, address, password length) but
without the human check, invite, closed registration or emailed code. It asks
for the password twice, reads one line from stdin when piped, or with
`--generate-password` makes a random one and prints it once. The address
counts as confirmed without proof, so the Users page shows it as bypassed,
and no Terms acceptance is recorded. A taken name or address exits 1 with
the reason.

The commands: `uv run admin-grant <username> admin|moderator` gives an
account a role or changes it, `uv run admin-revoke <username>` takes it away,
`uv run admin-list` shows who has one, and `uv run admin-reset-totp
<username>` clears a lost authenticator (and its recovery codes) so it is set
up again at the next sign-in. They refuse an unknown, banned or leaving
account and any change that would leave no admin; the last admin account
also can't be deleted. The Security page (`<ADMIN_PATH>/security`) shows how
many recovery codes are left and makes new ones after an authenticator code.
The Phones page (`<ADMIN_PATH>/devices`) pairs a phone with the renar admin
app: type an authenticator code, then scan the QR code it shows within five
minutes. The phone then signs in with a key that never leaves it, up to five
phones per account; each can be removed alone, and all of them go when the
account's password changes, it is banned or its role is revoked. A phone's
session can't pair another phone or make recovery codes.
The phone side is the open-source Android app
[renar-admin](https://github.com/Ran-n/renar-admin): it keeps the panel signed
in behind the phone's fingerprint or screen lock.

A `moderator` opens only Moderation, Reports, Moderation Decisions, Users and
its own Security page; on a user it can ban, unban, manage review rights,
verification and the sign-in limit, but not reset the password, change the
username or e-mail, grant premium or delete the account, and it can do
nothing to an account that holds a role. Anything else answers 403 and is
left off its dashboard.

Authenticator secrets are sealed with the key in `ADMIN_KEY_FILE`
(`admin.key` next to `.env`, created on first use); back it up apart from
the database. The server refuses to start while `.env` still holds the
retired shared login (`ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`,
`ADMIN_PASSWORD`, `ADMIN_TOTP_SECRET`): grant your account first, then
delete those lines.

On prod the admin path can also sit behind Cloudflare Access; see
[docs/anti-abuse.md](docs/anti-abuse.md#cloudflare-access-in-front-of-the-admin-path).

Every failed sign-in is an abuse strike (temp ban, then a permanent ban),
except from an IP in Exempt IPs. Locked yourself out? `uv run admin-unban
<ip>` lifts every ban on that IP; restart the server afterwards so it
forgets its in-memory copy (`sudo systemctl restart renar-backend` on prod).

TMDB responses are cached in memory for 6 hours.

Background tasks (episode check, episode history sync, film release date
refresh, TMDB metadata resync, ban-strike cleanup) each run on their own
schedule and can be independently enabled/disabled and rescheduled from
`<ADMIN_PATH>/periodic-tasks`.

## Tests

```powershell
uv run pytest
```

The suite spins up the app against a throwaway schema on the local Postgres
server (no `.env` or API keys needed) and covers every endpoint's happy and
error paths. Each run first drops the schemas and Temp folders that killed
runs left (`_test_leftovers.py`); a run going on in another window keeps its
own. That default run is the fast unit suite plus a few always-on
categories (`property`, `fuzz`, `snapshot`, `contract`); everything that spins up a real
process or hits the network is gated behind its own marker and selected
explicitly:

```powershell
uv run pytest -m integration        # real uvicorn process on a real socket
uv run pytest -m smoke              # fastest post-boot sanity check
uv run pytest -m regression         # curated critical-path subset
uv run pytest -m security           # bandit (SAST) + pip-audit (needs network)
uv run pytest -m load               # short headless locust burst
```

Lint and the clean-code limits (complexity, statements, locals, nesting, and
in `tests/test_code_limits.py` parameters, function and file length, and a
reason on every `# noqa`; see docs/design-decisions.md, "How the limits are
enforced"):

```powershell
uv run ruff format; uv run ruff check
uv run pytest tests/test_code_limits.py
```

Coverage is measured on a full run: every marker except `security`, so the
integration tests' live server (a subprocess) is measured too. The run fails
if branch coverage drops below `fail_under` (100%) in `pyproject.toml`; new
code needs tests, or goes if it can't run:

```powershell
uv run pytest -m "not security" --cov -n 4
```

`-n 4` (pytest-xdist) runs four workers. `-n auto` (one per CPU core)
is faster, about 27 minutes instead of 80 on the dev PC, but every worker
holds a full copy of the app and it once ran the PC out of memory. Each worker is its own process, so it gets its
own Postgres schema and temp folder (`tests/conftest.py`), and coverage
merges the workers' data. Leave it out to run in one process, e.g. to read
a failure's output in order. Hypothesis tests draw other examples per
worker, so a line only a random example reaches gets a direct test.

Every test drops and rebuilds its tables, and Postgres keeps an empty file
for each dropped one until its next checkpoint. If a run crawls (a few
percent an hour, `select 1` taking seconds), count the files in the test
database's folder (`data/base/<oid of reska>`): on 2026-12-09 a killed run
plus a hung one left 1.1 million, and every create or drop slowed to
seconds. Stop the run, wait for the count to fall (the next checkpoints
remove them, usually within ten minutes), then start again.

Mutation testing (`mutmut`, config in `pyproject.toml`'s `[tool.mutmut]`)
needs WSL or Linux — it has no native Windows support and isn't runnable
from a plain PowerShell/cmd shell.

## Notes

- Requires Postgres; set `DATABASE_URL` in `.env` (see `.env.example`).
- Schema is owned by Alembic (`alembic/versions/`); the app no longer creates tables itself.

## License

[PayBack License (PBL) v2.0](LICENSE). Free for personal and non-commercial use; commercial use needs a revenue-share agreement with the founder.
