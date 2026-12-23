<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/07 13:28:52.145659
+ Revised: 	2026/12/23 21:17:49.460547
-->

# Renar Backend

FastAPI backend for Renar — your personal media tracker (films, TV shows and books).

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
Both kinds read the latest release from every forge in `UPDATE_FEEDS`
(GitHub and GitLab): one forge that can't be reached is left out, and when
two name different newest releases nothing is offered until they agree.
The source depends on the project directory:

- **Git checkout** (`.git` present, e.g. the dev PC): the latest release's
  tag, never plain `master` commits. Before anything moves, the update
  downloads that release's signed tarball (the same signature and BLAKE3
  checks as below) and checks that the tag holds exactly its files (a symbolic link counts as unsigned), so a
  hijacked remote can't hand the server unsigned code. The update stages the new `pyproject.toml`, `uv.lock`
  and `alembic/`, runs `uv sync --locked` and `alembic upgrade head`, then
  fast-forwards the checkout. Rollback is `git reset --hard` to the old
  commit, so the button only works on `master` with no uncommitted changes
  and no commits the release lacks, and `git fetch` has to work.
- **Anything else** (a tarball deploy, e.g. prod): the latest release from
  `UPDATE_FEEDS` (GitHub's and GitLab's releases by default) and its notes. The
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

API docs: http://127.0.0.1:8000/docs, with `ENABLE_DOCS=true` in `.env` (off by default)

## Endpoints

- `GET /app-releases/latest?platform=android-<abi>` — unauthenticated; newest
  APK for that ABI (`version`, `size_bytes`, `sha256`, `blake3`, `notes`,
  `signature` (null when none was uploaded: the app refuses such a release), `download_url`), 404 when none, 422 for an unknown platform
- `GET /app-releases/{id}/download` — unauthenticated; the APK, named
  `renar-<version>-<abi>.apk`
- `GET /auth/username-available?username=…` — unauthenticated; whether the signup would take the name now
  (`available`, `reason` `taken` or `invalid`, and the form's `message`), by the register route's own rule;
  its own per-IP limit (`USERNAME_CHECK_PER_MINUTE`)
- `GET /auth/registration-status` — unauthenticated; returns `registration_open` and
  `invite_only` so the signup screen can render the invite-code field before submission
- `POST /auth/register` — create account; needs `accepts_terms: true`, 422
  without it (also accepts `invite_code` when
  `site_settings.invite_only` is `true`)
- `POST /auth/turnstile-session` + `GET /auth/turnstile-token/{session_id}` — the register screen's
  Turnstile captcha: a one-time session, polled until the widget hands back its token; 404 while
  Turnstile is off
- `POST /auth/confirm-email` (username, password and the e-mailed code) or `POST /auth/confirm-email-session`
  (signed in) — confirm the account's e-mail; `POST /auth/resend-confirmation` / `-session` send the code
  again; `POST /auth/change-unconfirmed-email` / `-session` fix the address before it is ever confirmed (the
  credential route also takes `code`, needed when the account has an authenticator: 401 "Wrong authenticator code"
  without it)
- `POST /auth/login` — get JWT token (form fields: username, password; username also accepts email,
  and matches in any case). An account with an authenticator gets
  `401 {"detail": "code_required", "challenge": …}` instead, and one with a role but no authenticator
  `403 {"detail": "authenticator_required", "challenge": …}`; the challenge lives ten minutes and opens only
  its next step
- `POST /auth/login/code` — the second step: JSON `{"challenge", "code"}` (6 digits, or one recovery code
  `xxxx-xxxx-xxxx`) gives the token; a wrong or reused code is `401 "Wrong authenticator code"`, a dead
  challenge `401 "This sign-in has expired; sign in again"`, and spent code guesses 429
- `POST /auth/authenticator/begin` — a new secret to set up (`secret`, `otpauth_uri`), with the access token
  and the account's `current_password` (400 when it's wrong or missing), or an `authenticator_required` challenge
  alone; 409 while one is on. `POST /auth/authenticator/confirm` with a code
  from it turns it on: the ten recovery codes, shown once, plus `access_token` when it finishes a sign-in
- `GET /auth/authenticator` — `enabled`, `required` (the account has a role) and `recovery_codes_left`;
  `POST /auth/authenticator/recovery-codes` (a current code) makes ten new ones;
  `POST /auth/authenticator/disable` (a current code) turns it off, 409 for an account with a role.
  A wrong code on these signed-in routes is 400, never 401 (which would sign the app out)
- Usernames: 3-50 characters after trimming, no `@`, no invisible characters, one alphabet (Latin may go
  with Japanese, Chinese or Korean). Two names that differ only by case, spaces or look-alike letters are the
  same name (`users/username_key.py`), so only one account can hold it; each keeps the spelling its owner typed
- `GET /auth/me` — current user; `DELETE /auth/me` — ask to delete the account: it stays usable for the
  site's grace period (`deletion_grace_days`), then the account and all its data are purged; 409 for the
  last admin. `POST /auth/me/cancel-deletion`, or signing in again, stops it
- `PATCH /auth/profile` — update username / email / language / avatar; also sets
  `show_original_titles`, home screen preferences (`home_hero_enabled`,
  `home_on_launch`, `home_progress_style`), and — with active premium —
  profile background image and UI theme (gruvbox is free; all other themes
  require a subscription); also sets `has_seen_welcome`
- `POST /auth/change_password` — change password; an account with an authenticator also sends a current
  `code`. The web account-deletion page (`/auth/account-deletion`) asks for the code too
- `GET /media` — list your items (filters: `media_type`, `status_filter`,
  `search`, `favorites_only`; [paged](#paging), at most 60 a page for free
  accounts and 240 for premium ones; optional `lang` (`en`, `gl`, `pt`, `es` or `eo`, 422 otherwise)
  returns localized title display names from cached TMDB translations,
  warming missing translations in the background)
- `POST /media` — save a film, series or book (`media_type` `film`, `tv_show` or `book`): a catalog title by its
  `title_id`, or `media_type` and `title` for one the catalog doesn't know. A show saved as `completed` gets its
  aired episodes marked watched, as a later `PATCH` to `completed` does. Private `notes` hold at most 10,000
  characters (422 past that, on `PATCH` too)
- `GET /media/{id}` / `PATCH /media/{id}` / `DELETE /media/{id}`
- `GET /media/keys` — `media_type`, `title_id`, `url` and `title` of every library entry, unpaged, for
  the "already in my library" marks
- `GET /media/ratings?title_id=...` (or `media_type` and `title` for a title the catalog doesn't know) — community average rating for a title
- `POST /media/ratings/batch` — community average rating for up to 100 `title_ids` at once
  (Explore's result grid, one request per page instead of one per card)
- `POST /media/{id}/rewatch` / `DELETE /media/{id}/rewatch` — log or undo the
  latest rewatch of a whole item or one episode; the first watch is never undone here (404 "No rewatch to
  undo" when there is no rewatch)
- `PATCH /media/{id}/watch-date` — set or correct the date of a first watch: `{season, episode, watched_at, utc_offset_minutes}`; without season and episode, a film's newest watch. 404 when not watched, 422 for a date that can't be a watch (no time zone, before 1900, more than 5 minutes ahead, or out of order with rewatches)
- `PATCH /media/{id}/rewatch-events/{event_id}` — set or clear the rating of one watch-through
- `PATCH /media/{id}/rewatch-events/{event_id}/date` — set the date of one watch: `{watched_at, utc_offset_minutes}`
- `PUT /media/{id}/watch-place` — where an episode's first watch (or, without season and episode, a film's newest watch) happened: `{season, episode, screen, provider_id}`; `screen` is `tv`, `computer`, `tablet`, `phone`, `cinema` or null, `provider_id` a platform from `GET /streaming/providers` or null, each on its own. 404 when not watched, 422 for an unknown platform or field, or a show without an episode
- `PUT /media/{id}/rewatch-events/{event_id}/place` — the same for one watch-through: `{screen, provider_id}`
- `GET /streaming/providers` — the streaming services TMDB lists, then the other platforms (a TV channel, a disc, a file, pirated, Jellyfin, Emby, Kodi, other; marked `own`, as is Plex), `[{id, name, logo_url, own}]`, merged from its movie and TV lists and kept 24 hours (fetched once however many requests find it expired); `?country=ES` (repeatable, up to 10) puts the services offered there first, without leaving any out; with TMDB down, the stored services, by name, and the other platforms, marked by the header `X-Catalog-Partial: 1`
- `PUT /media/{id}/episodes/{season}/{episode}`, `POST /media/{id}/episodes/bulk` and `POST /media/{id}/rewatch` take an optional `watched_at` (with `utc_offset_minutes`); on an episode already watched, `PUT` ignores it. `PUT`'s `rating` replaces the episode's grade: leaving it out (or null) clears it
- `GET /media/{id}/status-history` — every status the title has had, newest first, with the moment each was set (`changed_at`, null when unknown; `limit`, `offset`)
- `GET /media/{id}/rewatch-events` / `DELETE /media/{id}/rewatch-events/{event_id}`
  — list individual watch events, the first watch (`is_initial`) included, newest first, or remove one of them
- `PUT /media/{id}/poster` / `DELETE /media/{id}/poster` — premium: set a custom
  poster (TMDB alternate or upload) on one owned entry, or clear it back to default
  (clearing needs no premium)
- `PUT /media/{id}/backdrop` / `DELETE /media/{id}/backdrop` — premium: same as
  above for the landscape backdrop/banner image; clearing needs no premium
- `PUT /media/{id}/episodes/{season}/{episode}/still` /
  `DELETE /media/{id}/episodes/{season}/{episode}/still` — premium: per-episode
  custom still override; same shape as the item-level poster/backdrop
- `GET /catalog/search?q=...&type=film|series|book&language=en|gl|pt|es|eo` — titles of one kind, 10 films or series
  from TMDB (the titles Renar holds when TMDB is down) or 20 books from [Open Library](https://openlibrary.org) (no key
  needed). Each result is `{id, type, title, year, poster_url, overview, authors: [{name}], page_count}`, where `id` is
  the Renar title id to keep and `poster_url` an `/images/` URL. Requires `TMDB_API_KEY` in `.env` for films and series
  (free key from https://www.themoviedb.org/settings/api — v3 key or v4 read token both work)
- `GET /catalog/trending?type=...` / `GET /catalog/popular?type=...` — Explore feeds (books: Open Library's daily and
  yearly trending, the same shape)
- `GET /catalog/{id}?language=...` — a title's details for any type: `{id, type, title, year, poster_url, backdrop_url,
  overview, genres, authors, page_count, original_title, runtime_minutes, total_episodes, total_seasons, tagline,
  vote_average, vote_count, show_status, last_air_year, seasons, release_date}`; fields a kind lacks are null
  (`poster_url` is a premium user's own poster when they set one, as in search; the shared one otherwise)
- `GET /catalog/{id}/credits` — a film's or series' cast, crew and directors (or creators), each with `id` (the Renar
  person id) and `profile_url`
- `GET /catalog/{id}/seasons/{season}?language=...` — a series' episodes of one season, with guest stars and `still_url`
- `GET /catalog/{id}/artwork?kind=poster|backdrop` — a film's or series' alternate posters or backdrops, the list a
  custom picture is picked from: `[{artwork_id, preview_url, url}]`
- `GET /catalog/{id}/seasons/{season}/episodes/{episode}/stills` — the alternate stills of one episode, same shape
- `GET /catalog/{id}/editions?language=...&offset=0` — a book's editions, 50 a page (a shorter page is the last), the
  language's first, then newest first: `[{edition_id, isbn_13, isbn_10, page_count, publisher, publish_year, language, poster_url}]`
- `GET /catalog/{id}/adaptations` — a book's films and series, or a film's or series' books, from Wikidata:
  `[{id, type, title, year, poster_url, match: direct|part|whole, in_library}]`, stored and refreshed after 30 days;
  Wikidata down on a first look is 503 "Adaptations are unavailable right now"; Open Library down while a
  film's or series' books are first looked up is 502 "The book catalog is unavailable"
- `GET /catalog/isbn/{isbn}?language=...` — the book an ISBN-10 or ISBN-13 names (hyphens allowed):
  `{title: <details>, edition: <edition>}`; a bad check digit is 422 "Not a valid ISBN", an unknown one 404
  "No book with that ISBN". A book entry's `edition` (and `edition_source`: `guess|picked|isbn`) is guessed
  in the app language on `POST /media` (`language`), or set there and on `PATCH /media/{id}` with
  `edition_id` (the Renar edition id; null clears it) or `isbn`; an edition of another book is 422
  "That edition belongs to another book"
- `GET /images/titles/{id}/poster?size=`, `GET /images/titles/{id}/backdrop?size=`,
  `GET /images/titles/{id}/seasons/{season}/episodes/{episode}/still?size=`, `GET /images/people/{id}?size=`,
  `GET /images/artwork/{artwork_id}?size=`, `GET /images/editions/{id}?size=`, `GET /images/covers/{id}?size=` (the
  cover a book search result shows) — public pictures, stored once; sizes
  `w92`…`w1280` or `original`, a size outside them is 404
- `GET /media/by-title/{title_id}` — the caller's entry for one title (a title id from the catalog)
- `GET /stats` — watch time, films/episodes watched, shows completed, books read (`books_read`, rereads included), books being read (`books_reading`), pages read (`pages_read`), favorites, top genres; `utc_offset` (minutes east of UTC, default 0) is the caller's clock for watches without their own. Watch requests may send `X-UTC-Offset: <minutes>` so each watch keeps its local day (see design-decisions.md, "Each watch keeps the clock it was made on").
- `GET /stats/ranking/metrics` — premium: list of available leaderboard metrics
- `GET /stats/ranking?metric=...` — premium: percentile rank on one metric
  (defaults to the metric the user ranks best on)
- `GET/PUT/POST /media/{id}/episodes...` — per-episode watched/rating tracking
  (`PUT .../episodes/{season}/{episode}`, `POST .../episodes/bulk`); responses include
  overall grade, episode average and combined score, plus `season_completed`
  when the write just finished a season
- `PUT/DELETE /media/{id}/seasons/{season}/rating` — grade (1-100) for a season;
  only once every aired episode of it is watched (409 otherwise)
- `GET /media/episode-ratings?title_id=&season=&episode=` — community average of one episode;
  `GET /media/episode-ratings/show?title_id=...` — community average of every
  rated episode of a show, in one call; both answer 422 for a title that isn't a show
- `GET /diary?page=&page_size=&type=film|episode|book&from=&to=&utc_offset=&utc_offset_to=` — the
  account's watch log, newest first: one dated row per watched episode,
  completed film or finished book. `from`/`to` are UTC days unless `utc_offset` (minutes east
  of UTC, at the start of `from`; `utc_offset_to` at the end of `to`) gives
  the caller's own; `lang` takes the same languages as `GET /media`
- `GET /users/search`, `GET /users/{id}[/followers|/following|/media]`,
  `POST/DELETE /users/{id}/follow`, `GET /feed` — social graph and activity feed
  (`/media` and `/feed` are [paged](#paging)). A banned
  account's profile and sub-endpoints answer `410 Gone` ("This account is suspended"),
  and it is left out of search, the feed, follower and following lists
- `POST/DELETE /users/{id}/block`, `GET /users/blocked` — block a user (neither
  side sees the other's comments, reviews, profile or library, and a blocked
  profile answers 404 like a missing one), undo it, and list your own blocks
  ([paged](#paging))
- `POST/DELETE /users/{id}/report`, `POST/DELETE /media/reviews/{id}/report` —
  report a profile or a review to the moderators (optional `reason`), or take
  the report back; `reported_by_me` on the profile and review responses
- `GET/POST /comments`, `DELETE /comments/{id}`, `POST/DELETE /comments/{id}/like` and `.../dislike`,
  `POST/DELETE /comments/{id}/report` — comments (global per title, by its title id)
  with likes, nested replies and retractable reports; a reply's title/season/episode
  scope is resolved from its thread root, not stored per-reply. A comment on a film or book takes
  no `season` or `episode`; one on a show names both or neither (422 otherwise). `GET /comments`
  takes `sort=desc|asc` (newest or oldest thread first; default `desc`) and is [paged](#paging) by top-level
  comment, each page with at most 1000 of their replies, oldest first.
  Comments, reviews, ratings and list items answer 422 "That title is of another media type" for a
  `title_id` whose title has another media type than the request's
- `GET/POST /media/reviews?title_id=...` (or `media_type` and `title`), `PATCH/DELETE /media/reviews/{id}` —
  reviews of a title (`text` up to 10000 characters, `rating` 1-100), newest first and unpaged; one per
  user and title (409 for a second), written only by admin-whitelisted reviewers
- `POST/DELETE /media/reviews/{id}/like` and `.../dislike` — like or dislike a
  review; a user holds at most one of the two per review
- `GET/POST /lists`, `GET/PATCH/DELETE /lists/{id}`, `POST /lists/{id}/items`,
  `DELETE /lists/{id}/items/{item_id}`, `PUT /lists/{id}/items/reorder` — the account's own lists (`name` up to
  100 characters; an item is a catalog `title_id`, or `media_type` and `title`; 409 for a title already in the
  list); reorder takes every `item_ids` of the list in the new order, at most 2000. `GET /lists` is
  [paged](#paging)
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
  `DELETE /{id}`, `DELETE /notifications` for all of them) — new-episode notifications for tracked shows,
  newest first, [paged](#paging)
- `GET /badges/catalog` (public) — every badge with its subject and tier thresholds; `GET /badges/mine` — the caller's
  shelf and daily streak; `GET /users/{id}/badges` — the same for a profile the caller may see
- `GET /badges/unseen`, `POST /badges/seen` — the badges whose full-screen card is still to show, and marking them shown
- `GET /badges/progress`, `PUT /badges/showcase` — premium: how close every next tier is, and up to 6 badges to show first
- `GET /events` — server-sent events for the caller's other sessions; the
  token is checked again every 5 minutes, at most 10 streams per account
- `GET /upcoming` (+ `/history`) — countdown feed: next episodes and film premieres
  for tracked titles, soonest first and [paged](#paging), plus a history of past ones (its pages go back by date:
  `before`)
- `POST /export/data` (202; 409 while one is being built), `GET /export/data/status`, `GET /export/data/download`
  — build the account's Renar export in the background, follow it, and download it while it is ready (404
  otherwise; the download is the whole file, no HTTP range requests); works for a banned account too
- `GET /health` — `{"status": "ok"}` while the server answers; `GET /` — the same, with a
  message and the server's version
- `GET /import/sources` — the importers (`kind`, `label`) for the file picker
- `POST /import` (multipart `file`, optional `claimed_kind`) + `GET /import/status` — import a file in the
  background; the status endpoint reports progress. The kind is read from the file: a TV Time GDPR export
  zip, or a Renar export (a 7z archive with a
  `manifest.json` of format version 3). Titles in it are named by `source`, `ref`, `title`
  and `year`, never by a Renar title id; an export of another version is answered 422
  "This export is from an older version of Renar and can't be imported". One import per account at a time,
  whatever its kind (409 while one runs). A Renar export brings back everything but its `activity.json`, its `badges.json` (a file can be edited, so badges are
  only exported), the
  followers and the account's own identity (name, e-mail, premium); reviews only for an account on the reviewer
  whitelist and premium pictures only while subscribed, both counted as skipped otherwise. In both kinds, a file that unpacks to more than an import may read is 413 "This file is
  too large to import.", a damaged one 422 "This file is damaged and can't be read.", and a reader that can't
  start 503. `GET /import/status` shows a running import before a finished one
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
  - **Invite Codes** (`/invites`) — generate random 14-character invite codes with
    configurable max-uses (single/5/10/25/unlimited/custom) and optional expiry;
    revoke active codes on-page.
  - **Server Update** (`/update`) — one-click update (git checkout:
    the latest signed release's tag; otherwise the latest release tarball, signature- and BLAKE3-checked)
    with automatic rollback, see [Updating the server](#updating-the-server).
  - **App Releases** (`/app-releases`) — every uploaded Android APK per ABI,
    newest first, with a Latest pill and a delete button. Uploads come from
    renar-frontend's `uv run build apk --split --publish`, which calls
    `POST <ADMIN_PATH>/app-releases` (multipart `file`, `platform`, `version`,
    optional `notes` and `signature` (at most 2048 characters, kept as sent); 201 new, 200 identical re-upload
    (a missing signature is filled in, a stored one is kept), 409 same version with
    different bytes, 413 over 200 MiB, 422 not an APK).

#### Paging

Every list that can grow takes `limit` (1-500, default 60) and `offset` (default 0), answers 422 outside those
bounds, and says the size it used in the `X-Page-Size` header. A page shorter than that is the last one. An entry's
own short histories (`/media/{id}/status-history`, `/media/{id}/rewatch-events`) take the same two, up to 200 at a
time and 200 by default. `GET /diary` has numbered pages (`page`, `page_size`) because the app shows their count.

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
   It is the account's one authenticator: the app's sign-in asks for the
   same code, and an admin who signs in to the app first sets it up there.
3. For `--publish` uploads, also set `ADMIN_API_TOKEN` (see
   [docs/environment-variables.md](docs/environment-variables.md#admin-panel)).

#### Server commands

Everything the panel can change can also be changed from the server shell
(over SSH on prod), with one `uv run <command>`: a fresh prod with no admin
yet, a broken panel, a script. Each command calls the same function as the
panel's button, so the two can't drift; the actor it records is `shell`. A
command prints its result on stdout; a refusal is one line on stderr and
exit 1 (a usage error exits 2), and `--help` lists its options. A password is
never an argument: it is typed twice on a terminal, read as one line from
stdin when piped, or made with `--generate-password` and printed once.
`user-delete`, `invite-delete` and `app-release-delete` ask you to type the
username, code or id again (`--yes` for scripts). A moderation measure takes
`--reason <rule>` (`harassment`, `spam`, … see `--help`) and `--details`,
and its e-mails go out before the command ends. A setting, task or perk
changed from the shell reaches the running server within 5 seconds; an IP
unban needs a restart.

| Command | What it does | Example |
|---|---|---|
| `user-create` | Make an account with the register form's rules but none of a stranger's gates (human check, invite, closed registration, e-mailed code); the address counts as confirmed (shown as bypassed), no Terms acceptance is recorded | `uv run user-create ada ada@example.com` |
| `user-password` | Set a new password (paired admin phones go with the old one) | `uv run user-password ada --generate-password` |
| `user-edit` | Change the username and/or e-mail; with `--reason` a rename is a moderation measure | `uv run user-edit ada --username ada_l` |
| `user-list` | Every account with its titles, reviews, comments, lists, sign-ins, last activity, role and state; `--unused` keeps only accounts holding nothing and with no role (test accounts to tidy before `user-delete`) | `uv run user-list --unused` |
| `user-delete` | Delete the account and all its data; with `--reason` it is closed for a breach; never the last admin | `uv run user-delete ada --reason spam` |
| `user-cancel-deletion` | Stop a pending self-deletion | `uv run user-cancel-deletion ada` |
| `user-reset-onboarding` | Show the welcome screens again | `uv run user-reset-onboarding ada` |
| `user-verify` / `user-unverify` / `user-verify-deny` | Give or take the verified badge, or turn a request for it down | `uv run user-verify ada` |
| `user-premium` | Add days, set an end date, give forever, or take premium away | `uv run user-premium ada --days 30` |
| `tester-add` | Closed-test testers: lifetime premium and the tester mark for each address, given when its account confirms the e-mailed code, or at once if it already has | `uv run tester-add ada@example.com bea@example.com` |
| `tester-list` / `tester-remove` | Show the testers and the addresses still waiting; take an address off, or the mark off its account (premium stays) | `uv run tester-remove ada@example.com` |
| `user-ban` / `user-unban` | Suspend the account (signed out, reasons e-mailed) or lift it | `uv run user-ban ada --reason spam` |
| `user-review-unwhitelist` / `user-review-whitelist` | Take or give back the right to post reviews | `uv run user-review-unwhitelist ada --reason spam` |
| `comment-delete` / `review-delete` | Remove a comment or review and e-mail its author the reasons | `uv run comment-delete 42 --reason harassment` |
| `comment-dismiss` / `review-dismiss` / `profile-dismiss` | Keep the content, clear its reports, tell the reporters no rule was broken | `uv run profile-dismiss ada` |
| `decision-resend` | Send a failed, unsent or lost statement of reasons again | `uv run decision-resend 7` |
| `invite-create` / `invite-list` | Make an invite code (`--max-uses`, `--expires`) and print it; list every code | `uv run invite-create --max-uses 5 --expires 2027-01-31` |
| `invite-revoke` / `invite-restore` | Stop a code, or undo that | `uv run invite-revoke <code>` |
| `invite-reset-uses` / `invite-restore-expiry` | Set the use count back to 0; give an expired code a new expiry (none without `--expires`) | `uv run invite-restore-expiry <code> --expires 2027-06-30` |
| `invite-delete` | Remove a code for good | `uv run invite-delete <code>` |
| `site-setting` | List the site settings, show one, or change one with the Settings page's bounds | `uv run site-setting ban_minutes 30` |
| `site-task` / `site-task-interval` | List the background tasks, switch one on or off, set its interval in minutes | `uv run site-task episode_check off` |
| `badge-backfill` | Award the badges already earned by the watches in the database, silently; safe to repeat. Run it once after the release that adds badges | `uv run badge-backfill` or `uv run badge-backfill --user 42` |
| `site-premium` | List the premium perks, or switch one on or off for everyone | `uv run site-premium ranking off` |
| `legal-notices-send` | Tell every account not told yet that the legal texts changed | `uv run legal-notices-send --owner-approved` |
| `app-release-list` / `app-release-delete` | List the uploaded APKs with their ids; remove one and its file | `uv run app-release-delete 3` |
| `admin-grant` / `admin-revoke` / `admin-list` | Give an account a panel role (`admin` or `moderator`) or change it, take it away, show who has one; never leaves no admin | `uv run admin-grant ada admin` |
| `admin-reset-totp` | Clear a lost authenticator (and its recovery codes) of any account, with a role or not; the password alone signs in again, and an account with a role sets one up again at the next sign-in | `uv run admin-reset-totp ada` |
| `admin-unban` | Lift every ban and strike on an IP; restart the server afterwards | `uv run admin-unban 203.0.113.9` |
| `backup-pull` | Copy prod's database dump and images here ([Backups](#backups)) | `uv run backup-pull --dest <folder>` |
| `deploy-prod` | Deploy a release tag to prod ([Updating the server](#updating-the-server)) | `uv run deploy-prod v1.2.3` |
| `renar-backend-sign` | Make and check release signatures ([Releases and their signature](#releases-and-their-signature)) | `uv run renar-backend-sign verify <tarball>` |

To tidy test accounts, take a dump first (`ssh renar-prod 'sudo -u postgres pg_dump -Fc renar >
/root/renar-backups/pre-cleanup-$(date +%Y%m%d-%H%M%S).dump'`), see what is unused with
`user-list --unused`, then `user-delete <name> --yes` each one. Never delete `playreview`: it is the
sign-in Google Play's reviewers use, and never delete an account with a panel role.

Two panel actions have no command: the sign-in rate-limit reset lives only
in the running server's memory (restart the server to clear it), and the
admin's own sign-in, authenticator, recovery codes and phones belong to the
browser session (`admin-reset-totp` covers a lost phone).
`tests/test_panel_commands.py` fails when a new panel action has neither.

The role commands refuse an unknown account and any change that would
leave no admin, and `admin-grant` also refuses a banned or leaving account
(taking a role or an authenticator away from one is allowed); the last admin account also can't be
deleted. The Security page (`<ADMIN_PATH>/security`) shows how
many recovery codes are left and makes new ones after an authenticator code.
The Phones page (`<ADMIN_PATH>/devices`) pairs a phone with the renar admin
app: type an authenticator code, then scan the QR code it shows within five
minutes. The phone then signs in with a key that never leaves it, up to five
phones per account; each can be removed alone, and all of them go when the
account's password changes, it is banned or its role is revoked. A paired
phone can do everything its admin can, pairing another phone included.
For a week after a pairing the dashboard says "New phone paired"; press
**It was me** to hide it for that phone. From a phone that takes an
authenticator code, so a phone someone else paired can't hide its own warning.
The phone side is the open-source Android app
[renar-admin](https://github.com/Ran-n/renar-admin): it keeps the panel signed
in behind the phone's fingerprint or screen lock.

A `moderator` opens only Moderation, Reports, Moderation Decisions, Users and
its own Security page; on a user it can ban, unban, manage review rights,
verification and the sign-in limit, but not reset the password, change the
username or e-mail, grant premium or delete the account, and it can do
nothing to an account that holds a role, nor to its comments and reviews. Anything else answers 403 and is
left off its dashboard.

Authenticator secrets are sealed with the key in `ADMIN_KEY_FILE`
(`admin.key` next to `.env`, created on first use); back it up apart from
the database. The server refuses to start while `.env` still holds the
retired shared login (`ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`,
`ADMIN_PASSWORD`, `ADMIN_TOTP_SECRET`): grant your account first, then
delete those lines.

On prod the admin path can also sit behind Cloudflare Access; see
[docs/anti-abuse.md](docs/anti-abuse.md#cloudflare-access-in-front-of-the-admin-path).
Every admin reply carries `Cache-Control: no-transform` so Cloudflare leaves the HTML alone: its Email
Address Obfuscation turned addresses into "[email protected]" and decoded them only on a full page load,
so the tables' Refresh button showed the placeholder (fixed in 0.31.0). Keep that header if the
security-headers middleware changes.

Every failed admin sign-in is an abuse strike (temp ban, then a permanent
ban), except from an IP in Exempt IPs; the app's sign-in only slows a wrong
password down. Locked yourself out? `uv run admin-unban <ip>` lifts the
stored bans on that IP; restart the server afterwards so it
forgets its in-memory copy (`sudo systemctl restart renar-backend` on prod).

TMDB and Open Library responses are cached in memory for 6 hours. Open
Library failing answers 502 "The book catalog is unavailable", never an empty
list.

Background tasks (episode check, episode history sync, film release check,
strike cleanup, e-mail confirmation cleanup, export cleanup, TMDB metadata
resync, account purge, title cleanup, unmatched title retry, adaptations
refresh and book edition guess) each run on their own schedule and can be independently enabled/disabled and rescheduled from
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
uv run pytest -m timing -n 0        # speed comparisons, alone (load skews them)
```

Lint and the clean-code limits (complexity, statements, locals, nesting, and
in `tests/test_code_limits.py` parameters, function and file length, and a
reason on every `# noqa`; see docs/design-decisions.md, "How the limits are
enforced"):

```powershell
uv run ruff format; uv run ruff check
uv run pytest tests/test_code_limits.py
```

Coverage is measured on a full run: every marker except `security` and
`timing` (run alone, above), so the integration tests' live server (a subprocess) is measured too. The run fails
if branch coverage drops below `fail_under` (100%) in `pyproject.toml`; new
code needs tests, or goes if it can't run:

```powershell
uv run pytest -m "not security and not timing" --cov -n 4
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

## Data sources

- Film and TV data and images: [The Movie Database (TMDB)](https://www.themoviedb.org). This product uses the TMDB API but is not endorsed or certified by TMDB.
- Show lookups during TV Time imports: [TheTVDB](https://thetvdb.com).
- Books, authors and covers: [Open Library](https://openlibrary.org), a project of the Internet Archive.
- Which films and series are based on which books: [Wikidata](https://www.wikidata.org) (CC0).

## License

[PayBack License (PBL) v2.1](LICENSE). Free for personal and non-commercial use; commercial use needs a revenue-share agreement with the founder.
