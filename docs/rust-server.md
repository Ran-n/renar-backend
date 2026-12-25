<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:48.621557
+ Revised: 	2026/12/25 20:50:56.292030
-->

# The Rust server

[README](../README.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md)

`rust/` holds the server that will replace the Python one in `src/`. It answers
the same requests in the same way, on the same PostgreSQL database.

**It isn't ready to serve anyone.** Only the routes below exist. To the guard,
an app asking for any other is a scanner walking unknown paths, and its address
gets banned.

| Ported | Routes |
|---|---|
| The server itself | `GET /`, `GET /health`, `GET /favicon.ico`, `GET /breren-logo.svg`, `GET /robots.txt` |
| Accounts | all of `/auth`: signing up, confirming an address, signing in, the authenticator, the profile, the password, deleting the account and its web page |
| Pictures people uploaded | `GET /images/{hash}` |
| The catalogue | all of `/catalog`: searching, trending, a title's page, its credits, seasons, streaming services, editions, adaptations and pictures; `GET /streaming/providers` |
| Social | `/users` (search, profiles, following, blocking, reports, their libraries), `/feed`, all of `/media/reviews`, `/comments`, `/notifications` and `/events`; badges are Statistics' |
| The library | all of `/media` (entries, episodes, seasons, rewatches, watch dates and places, own pictures, ratings), `/lists`, `/upcoming` and `/diary`; `/media/reviews` is Social's |
| Statistics | `GET /stats` and the ranking; all of `/badges`, `GET /users/{user_id}/badges`; all of `/premium`; the newest app release and its download; all of `/svc` |
| Upkeep | no route: the periodic tasks, HTTPS, a clean stop, and [seven commands](#commands) |

A session is a token the client keeps. There is no route to renew one or to
sign out, in either server: a client checks its token with `GET /auth/me` and
signs out by forgetting it.

## Layout

```
rust/
├── contract/                what the Python server answered, for the tests
│   └── vectors/             values its code made: tokens, hashes, names, settings
├── scripts/                 what writes the contract and the baseline schema
└── crates/
    ├── model/               rules only: no database, no HTTP, the time is an argument
    │   ├── auth/            names, passwords, tokens, challenges, codes
    │   ├── titles/          films, series and books: ISBNs, picture addresses, which edition is likely
    │   ├── library/         statuses, how far someone is, episodes and pages
    │   └── guard/           limits, bait, bans, who a request comes from
    ├── platform/
    │   ├── settings/        the environment
    │   ├── logging/         the console and the daily files
    │   ├── pictures/        uploaded pictures: checking, cropping, the files
    │   └── database/        connections, the schema, every SQL statement
    ├── outside/             other people's services, one crate each
    │   ├── http/            the client they share: patience, caches, pictures
    │   ├── tmdb/            films and series
    │   ├── open-library/    books
    │   ├── wikidata/        which film a book became
    │   ├── tvdb/            episodes TMDB doesn't have
    │   ├── mail/            e-mail, through Brevo
    │   ├── forges/          the newest release of this server; nothing uses it yet
    │   └── turnstile/       the check that a person signs up
    ├── api/
    │   ├── shared/          a request's way in and out; reading and refusing it
    │   ├── titles/          what several areas do with a title: fetching and storing it, its
    │   │                    pictures, and an entry as every answer has it
    │   ├── service/         the routes of the server itself
    │   ├── account/         the routes of `/auth`
    │   ├── catalogue/       the routes of `/catalog`
    │   ├── library/         the routes of `/media`
    │   ├── social/          the routes between accounts: profiles, reviews, comments, notifications, events
    │   └── statistics/ transfers/ panel/    empty: see "What is left"
    ├── app/
    │   ├── server/          the program
    │   └── upkeep/          the periodic tasks, and what the commands do
    └── tools/
        ├── contract-server/ the same server for `tests/contract/check.py`, with its test-only routes
        ├── fake-service/    a stand-in for an outside service, for a test
        └── test-database/   a throwaway schema for a test
```

`api/shared/src/server.rs` lists the layers a request goes through, in order.
A new area is a crate in `api/` whose `routes()` is added in
`app/server/src/run.rs`, in the order `src/renar_backend/main.py` has it: the
first route that fits a path wins.

## Running it

```bash
cd rust
cargo run --bin renar-server -- --host 127.0.0.1 --port 8001
```

Without options it listens on every interface, port 8000. It reads the
[settings](environment-variables.md) from the environment only: a `.env` file
is for whatever starts it to load. The log files, and relative paths in the
settings, are in the folder it is started from.

**HTTPS:** when that folder has `certs/certbot-config/live/api.renar.app/fullchain.pem` and `privkey.pem`, it speaks
HTTPS only, TLS 1.2 or newer, on the same port; with neither, plain HTTP. With only one of them, or files that don't make a
certificate, it doesn't start. They are read once: after a renewal it has to be restarted, as `certbot-renar.service` does.

**Connections:** at most 2,000 are open at once, and 200 from one address (an IPv6 one counts by its first 64 bits);
Cloudflare and proxies on the same computer have no limit of their own. More are closed at once, which the log says once
a minute. The service manager must allow at least as many open files (`LimitNOFILE` of systemd). A connection ends after
30 seconds without a request or with an unfinished head, and after 2 minutes in which nothing of a body comes or nothing
of an answer is taken; a slow one, or a quiet `/events`, stays.

**Periodic tasks:** they begin 15 seconds after the start, each in a loop of its own. `site-task` shows them, and the
table `periodic_task_runs` says how the last run of each went.

**Stopping:** Ctrl+C or SIGTERM. Open `/events` streams end at once and the apps connect again; requests get 5 seconds;
a task stops where it is, but an account or an export that is being deleted is deleted whole; then the last counts are
written. Each of the four has 5 seconds, so it takes 20 at most.

### Commands

With the name of a command first, it does that instead of serving. It needs the server's environment and folder, and
can run beside it:

```bash
renar-server site-task                      # every task: whether it is on, and how often
renar-server site-task title_gc off
renar-server site-task-interval title_gc 720
renar-server admin-unban 203.0.113.9        # then restart the server, which remembers its bans
renar-server badge-backfill [--user 7]
renar-server app-release-list
renar-server app-release-delete 12 [--yes]
renar-server tester-list
```

They take and say what the Python ones do ([user guide](user-guide.md)). What was done goes to standard output, the
rest to standard error; the exit code is 1 when it was refused and 2 when it was called wrongly. A command logs to the
console only, because the daily files are the running server's.

### At the start

When it starts it looks at the database:

| The database | What happens |
|---|---|
| Empty | It gets the tables, and alembic's version table says so |
| At the alembic revision this server knows | Nothing is changed |
| At another revision | The server doesn't start; it names both |
| Has tables but no revision | The server doesn't start |

## Keeping it the same

The tests repeat what was recorded, so they need no Python. The scripts that
record do, and start their own PostgreSQL and Python server on 127.0.0.1, with
made-up accounts and no outside services:

```bash
uv run python rust/scripts/contract.py             # every group of requests, or the ones named
uv run python rust/scripts/vectors.py              # tokens, hashes, names, codes, settings
uv run python rust/scripts/baseline.py             # the schema; `check` compares instead
uv run python rust/scripts/unicode_tables.py       # how letters fold
cd rust && cargo build && cd .. && uv run python rust/scripts/cross_check.py
```

`cross_check.py` runs both servers on one database that alembic made, and uses
each one's tokens and challenges on the other.

`tests/contract/check.py` asks about a thousand requests more, of every area,
against any server ([its README](../tests/contract/README.md)). It needs routes
that empty the database, which only the contract server has:

```bash
cd rust && cargo run -p renar-contract-server -- --port 8011        # add --profile guarded for its cases
uv run python tests/contract/check.py http://127.0.0.1:8011 --area accounts
curl -X POST http://127.0.0.1:8011/_contract/stop                   # ends it and drops its schema
```

All of it at once, each area on a server of its own (about a minute; `scripts/ci.sh` does it before every push):

```bash
cd rust && cargo build -p renar-contract-server && cd ..
uv run python rust/scripts/contract_check.py rust/target/debug/renar-contract-server
```

What isn't ported yet is left out there by `tests/contract/unported.json`, and nowhere else. A case listed in it that
answers as recorded is an error too, so whoever ports it takes it out.

The contract server logs `answering on http://…` when it is ready. It uses the tests' scratch
database (`RENAR_TEST_DATABASE_URL`, else `reska` on this PC) in a schema of its
own, and refuses any other. [Why it is a program of its
own](design-decisions.md#the-contract-server-is-a-program-of-its-own-decided-2026-12-25).

The contract server never calls an outside service. Its answers of TMDB, Open Library and Wikidata are in
`rust/crates/tools/contract-server/answers.json`, which `uv run python rust/scripts/outside_answers.py` writes from the
same made-up titles the recorder uses.

The tests use the same local database as the Python ones, or the one in
`RENAR_TEST_DATABASE_URL`, each in a schema of its own.

## Where it differs

On purpose, and only where no client can depend on it:

- Times in answers are always in UTC (`Z`). The Python server writes them in
  the database server's time zone, which comes to the same when that is UTC.
- A text field of a form sent as a file counts as missing. The Python server
  answers with the insides of one of its own classes.
- JSON that no field could take anyway (`NaN`, `1e999`, half of a surrogate
  pair) is answered as a validation error, and JSON in UTF-16 with 400.
- A request that gets no database connection within 5 seconds fails. The
  Python server waits 30 when they are all in use.
- A connection isn't held while a password is checked.
- `/auth/me` and signing in read the site's settings from memory, at most 5
  seconds old.
- The guard forgets old counts and offences once a minute, not on a request.
- `LOG_LEVEL=CRITICAL` logs errors too, and a log line never holds a line break.

- `GET /images/{hash}` sends no `ETag`, no `Last-Modified` and no part of a
  file. The address is the picture's own hash and may be kept for a year, so no
  client asks twice.
- A refusal answers at once, and the rest of a body still on its way is read and
  thrown away, up to 20 MB and 30 seconds.
- An answer of TMDB over 8 MB, or with a field of another type than it documents, counts as TMDB being unavailable
  (502). The Python server reads any size, and some wrong types.
- A date an outside service writes in the compact or the week form (`20190102`, `2019-W01-3`) counts as missing.
- Making a title that others keep making at the same moment answers 503 at the end, not 500.
- An e-mail address whose domain has an `xn--` part that can't be decoded is refused with other words.
- An address kept for special uses, which the Python server can store for an operator but not send, is sent by
  `/auth/me` instead of answering 500.
- What counts as a letter in the name before an e-mail address (`Ana <ana@example.com>`) follows Rust's tables, which
  differ from Python's in a few rare scripts.
- `titles.updated_at` is set on every write to a title, also when nothing in it changed.
- Whether someone is a person is only believed when Turnstile's `success` is
  `true` itself.
- Deleting a comment holds every reply beneath it first, so one written at the
  same moment waits and is refused (404). The Python server can answer 500.
- Following, blocking, reviewing and reporting look before they insert and also
  say `ON CONFLICT DO NOTHING`, so a request that loses a race with its own twin
  has nothing to recover from.
- A follow, block, reaction or report the database refuses because what it
  names is gone answers 404, whatever rule refused it. The Python server
  answers 500 for any refusal but that one.
- Every catalogue is asked before an entry is held, so linking an entry to a
  catalogue title is kept even when the episodes or the edition asked for in the
  same request then fail. An entry deleted twice at the same moment answers 404
  to the second request.
- A name missing in the reader's language is fetched with the request for a title's full details, so its credits
  in that language are stored too. The Python server asks for the plain details.
- Where `/stats` breaks a tie (shows watched as much, genres, weekdays), the
  older entry or watch counts first. The Python server takes whatever order the
  database gives.
- An app release's `ETag` is the file's BLAKE3 hash. Several ranges that don't
  join are answered with the whole file; one range, which is how the app resumes
  a download, is answered as by the Python server.
- Two changes of one colour map at the same moment both stay. The Python server
  can lose one.

- The titles of a periodic task are read when their turn comes, not all at the start, and what TMDB says of them isn't
  kept in memory. So a run needs little memory, however many titles there are.
- A task that guesses a book's edition leaves an entry alone whose reader chose one meanwhile. The Python server
  overwrites it.
- Two runs that find the same new episode at the same moment tell of it once.
- When whether a task is on can't be read, each task keeps its own last answer. The Python server keeps one for all.
- An account that asked to be deleted, or never confirmed its address, is looked at again right before it goes: one
  whose owner came back in that moment stays.
- A caller that never finishes the handshake of HTTPS is dropped after a minute, and holds nobody up meanwhile.
- `site-task` and the others don't read a `.env` file, as the server doesn't.
- An ordinary body may have 1 MB, and JSON at most 100,000 values. `PATCH /auth/profile` and the three routes that
  take a picture for an entry take 20 MB from someone with a token; without one, more than 1 MB is answered with the 401
  before the body is read. More is refused as ever (413); too many values are answered like JSON nested too deep (400).
- For a path or a method no route has, the length of the body doesn't matter: the answer is 404 or 405.
- A name or address of over 1,024 bytes typed to sign in is nobody's: it gets the answer of an unknown one, and isn't
  looked for.
- Signing in, setting an authenticator up, changing the password and everything about the account's addresses hold the
  account and look at it again before they write. When its password was changed meanwhile, the answer is that of a wrong
  password (401), or of an expired sign-in for the second step (401); when its address was confirmed meanwhile, 400 as
  if it had been before. A code only ever confirms the address the account has, or is moving to, at that moment.
- Two pictures are decoded at a time; more wait. One with 16 bits a colour is refused as too large (422) from 25 million
  pixels on, or 33 without transparency: it takes as much memory as one of 50 million otherwise.
- A new catalogue picture is only kept while all of them take under 5 GB, the disk has 2 GB free, and its caller's
  address caused under 500 MB in the last hour. Otherwise it is given all the same and fetched again next time; with 20
  such pictures on their way at once, the next gets the 502 of a catalogue that is away. Nothing kept is deleted.
- The Turnstile keys for development are for a listed host name asked for from the same computer. The Python server looks
  at the host name only.
- With only one of the two certificate files the server doesn't start. The Python server speaks plain HTTP then.
- [Connections](#running-it) have limits: how many, and how long one may stay quiet.

## What is left

Transfers, Panel, and the commands under [Upkeep](#upkeep). There were six areas, which six people can port at the same time: no file with code belongs to two of them. An area is a crate
with its routes, one module of `rust/crates/platform/database/src/` for its SQL, and a file of its name in each of
`app/server/tests/it/` and `platform/database/tests/it/`. All of that exists already, empty, and is named in the
workspace, in the route list (`app/server/src/run.rs`) and in the database crate, so nobody has to edit those.

Whoever merges puts together what everyone does touch: `CHANGELOG.md`, the table at the top of this page, `Cargo.lock`,
and `rust/Cargo.toml` when an area needs a library nobody used yet or makes a crate of its own. Two places outside the
areas have one owner: `api/shared/src/server.rs`, where Cloudflare Access becomes a layer, is Panel's, and
`app/server/` is Upkeep's. Transfers asks Upkeep for a line in `run.rs` if reading an archive has to be stopped with
the server.

A case file is named after what it is about, so some of its cases call another area's routes. They pass once that area
is in too; the numbers below say which.

| Area | Crate | SQL module | Python lines | Contract areas |
|---|---|---|---|---|
| [Library](#library) | `api/library` | `library/` | 4,900 | `library`, `lists` |
| [Social](#social) | `api/social` | `social/` | 2,200 | `social`, `comments`, `notifications` |
| [Statistics](#statistics) | `api/statistics` | `statistics/` | 2,400 | `stats`, `premium`, `server` |
| [Transfers](#transfers) | `api/transfers` | `transfers/` | 6,500 | `transfers` |
| [Panel](#panel) | `api/panel` | `panel/` | 11,100 | `admin`, `moderation` |
| [Upkeep](#upkeep) | `app/upkeep`, `app/server` | `upkeep/` | 5,900 | none |

Paths of Python files are under `src/renar_backend/`.

### To port an area

1. Read its cases in `tests/contract/cases/`, what `tests/contract/uncovered.json` says they don't reach, and the
   Python files below. Do what they do, oddities included; what differs on purpose goes in
   [Where it differs](#where-it-differs).
2. Add its routes to its crate's `routes()`, in the order the Python router has them: the first route that fits a path
   wins. `every_route_can_be_reached` in `app/server/tests/it/start.rs` fails when one is hidden by another.
3. Put its SQL in its own module, as methods of `Work`. The module is public, so its types need no line in `lib.rs`.
   A number from a request that has no upper limit in Python is read with `Whole::any()` and bound as
   `$1::bigint::integer`: one too large is then refused by PostgreSQL and answered with the same 422.
4. Run its cases until none differs, then write tests for what the cases don't reach: two requests at once, someone
   else's things, a service that is away.

```bash
uv run python tests/contract/check.py http://127.0.0.1:8011 --area library
```

A piece two areas need goes in a shared crate in a commit of its own, before either uses it. These are there. No
recorded case reaches `Page`, `NamedTitle` by name, `EntryOut::for_others`, `EntryOut::named` or `Work::notify` yet:
they are written from the Python code, so whoever calls one first checks it.

| Need | Use |
|---|---|
| Reading and refusing a request | `renar-api-shared`: `Fields`, `Text`, `Whole`, `Choice`, `List`, `Nested`, `ApiError`; `Page` for `limit` and `offset`; `Asked::utc_offset` for the caller's clock |
| Who asks | `App::signed_in` |
| The title a request names, by number or by name | `renar_api_titles::NamedTitle` (`title_query.py`); `hold_title` before something points at it |
| An entry in an answer | `Work::entry` or its own query, `Work::sheets`, then `EntryOut::of`; `for_others` when the reader isn't its owner |
| An edition in an answer | `EditionOut` |
| Refreshing a title, its episodes, a book or its links | `renar_api_titles`: `current_details`, `sync_seasons`, `sync_announced_seasons`, `ensure_seasons`, `read_book`, `refresh_links` |
| Making or joining titles | `Work::find_or_create_title`, `fill_title`, `merge_titles` |
| Making an entry, marking episodes, grading | `Work::add_entry`, `mark_episodes`, `follow_watches`, `grade`, `add_first_watch`; take `lock_entry` first |
| A notification | `Work::notify`, then `App::events` to say so once it is committed |
| Telling a person's open apps | `App::events` |
| After a watch changed | `App::watched`, awaited before the answer; what listens is in `renar_api_statistics::WATCHERS` |
| Work for after the answer | `App::later` |
| Decoding a picture | `App::read_upload`, or `App::decode` around `normal_jpeg`; hold no transaction meanwhile |
| Changing what someone just proved a password for | `Work::lock_account` first, and compare `password_hash`; `Work::change_password` gives the moment sessions must be newer than |
| A file as an answer | `file_answer`, or `file_body` for a part of it |
| Work that must not stop when the caller hangs up | `App::to_the_end` |
| A body over 1 MB | `Route::long_bodies(most, may)`: `may` says who, before the body is read. `App::has_token` for a signed-in person (an import: 210 MB); the panel brings its own for its session or API token |
| A picture someone sends, or one the catalogue offers | `App::keep_picture`, `drop_pictures`; `renar_api_titles::download_artwork` |

Never hold a transaction while an outside service is asked: read, let go, ask, begin another.

### Library

- **Routes:** the rest of `/media` (the list, keys, by title, ratings, changing and deleting an entry, own pictures,
  episodes, rewatches, watch dates and places, `/media/{item_id}/seasons`), `/lists`, `/upcoming`, `/diary`.
- **Python:** `routers/media.py`, `seasons.py`, `lists.py`, `upcoming.py`, `diary.py`, `_book_editions.py`,
  `_book_entries.py`, `_media_fields.py`, `_row_refresh.py`; `catalog/progress.py`, `watch_dates.py`, `watch_next.py`,
  `watch_places.py`, `status_history.py`; `list_locks.py`; `schemas/media.py`, `watch.py`, `lists.py`.
- **Cases:** `library.json` (233), `lists.json` (50), and in `stats.json` the 28 of `/diary` and `/upcoming`.
- `GET /media` has a page size of its own (`_page_size` in `media.py`), which depends on who asks: not `Page`.
- **Uses:** titles, editions, episodes, entries and watches. It owns `library/` of the database crate and
  `renar-model-library`; the watch order (`watch_next.py`) and the watch dates it adds there are what Transfers needs.

### Social

- **Routes:** `/media/reviews`, `/users` (search, profiles, following, blocking, reporting, another's library),
  `/feed`, `/comments`, `/notifications`, `/events`.
- **Python:** `routers/reviews.py`, `social.py`, `blocks.py`, `comments.py`, `notifications.py`, `events.py`;
  `social/` but for `notifier.py`; `schemas/community.py`.
- **Cases:** `social.json` (69), `comments.json` (106, of them 43 of reviews), `notifications.json` (27). Those of
  another person's badges are in `stats.json`, those of a premium profile in `premium.json`.
- **Uses:** `NamedTitle`, `EntryOut::for_others`, `Page`, `App::events`. Its routes come before the library's, or
  `/media/{item_id}` would take `/media/reviews`.

### Statistics

Ported. What other areas call:

- **Panel:** publishing, listing and deleting app releases are `store_upload`, `all_by_platform` and `delete` of
  `renar_api_statistics::releases`.
- **Upkeep:** the badge backfill command calls `renar_api_statistics::badges::evaluate` with
  `Telling::Nothing`, one account at a time.
- **Not ported:** `flair` and `switch_feature` of `users/premium.py` have no caller in this area. Social, which shows
  the badge and colours beside a name, and Panel, which switches the perks, bring them.

### Transfers

- **Routes:** `/import`, `/export`.
- **Python:** `routers/imports.py`, `export.py`; `users/renar_import*.py`, `tvtime_import.py`, `tvtime_export.py`,
  `import_*.py`, `export*.py`, `archive_reader.py`, `archive_worker.py`.
- **Cases:** `transfers.json` (30, of them six that look at the result through other areas' routes). They reach little of the importers: the Python tests of the importers are the
  better list of what must hold.
- **Uses:** titles, entries, watches (`Origin::Imported` and `Assumed`), pictures. Export and the readers can start at
  once; the importers' last step waits for Library's watch order and dates.

### Panel

- **Routes:** everything under `ADMIN_PATH`.
- **Python:** `routers/admin/`; `moderation/`; `users/admin_*.py`, `account_*.py`, `cf_access.py`; `invite_codes.py`;
  `legal_notices.py`, `legal_notice_texts.py`; `site_settings_edit.py`.
- **Cases:** `admin.json` (75), `moderation.json` (46, of them four of Social's routes), and the 10 of
  `/admin/app-releases` in `server.json`, which upload a version with the token.
- **Uses:** accounts, roles, authenticator codes, the site's settings, bans, `Work::notify`, the mailer.
- It is the largest. Once the frame, the sign-in and the role check are in, `moderation/` with its four pages (2,200
  lines: `account_moderation.py`, `decisions.py`, `moderation.py`, `reports.py`) can go to a second person.

### Upkeep

Ported, but for what waits for Panel and for a decision. What others call or need to know:

- **Panel:** `renar_platform_database::upkeep` has the list of tasks with their names, headings and usual intervals
  (`TASKS`, `INTERVALS`), the statements that switch them, and `lift_bans`. `remove_account` was taken from Panel as it is.
- **Transfers:** the export of an account is `media/exports/<id>.7z`, deleted with its row by `app/upkeep/src/exports.rs`.
  When exports keep something in memory about a job, that has to be forgotten there too.
- **A new task** needs an entry in `TASKS` and one in `app/upkeep/src/run.rs`; a test fails when one is missing.
- **A new command** needs an entry in `COMMANDS` (`app/upkeep/src/commands.rs`).

Commands that wait for Panel's modules, because they change accounts or decide on reports:

| Commands | Need |
|---|---|
| `admin-grant`, `admin-revoke`, `admin-list`, `admin-reset-totp` | roles and authenticators (`users/admin_accounts.py`) |
| `user-create`, `user-password`, `user-edit`, `user-delete`, `user-cancel-deletion`, `user-reset-onboarding`, `user-list` | the panel's changes to accounts (`users/account_*.py`) |
| `user-verify`, `user-unverify`, `user-verify-deny`, `user-premium`, `tester-add`, `tester-remove` | the same, with their notifications |
| `user-ban`, `user-unban`, `user-review-whitelist`, `user-review-unwhitelist` | `moderation/account_moderation.py` |
| `comment-delete`, `comment-dismiss`, `review-delete`, `review-dismiss`, `profile-dismiss`, `decision-resend` | reports, decisions and their letters (`moderation/`) |
| `invite-create`, `invite-list`, `invite-revoke`, `invite-restore`, `invite-restore-expiry`, `invite-reset-uses`, `invite-delete` | `invite_codes.py` |
| `site-setting`, `site-premium`, `legal-notices-send` | `site_settings_edit.py`, `switch_feature` of `users/premium.py`, `legal_notices.py` |

These stay in Python, because they run on the developer's PC: signing a release (`release_sign.py`), fetching backups
(`backup_pull.py`, `backup_remote.py`) and deploying (`deploy_*.py`). Deploying has to learn to send a built server
instead of running `uv sync` and alembic there.

How a compiled server is updated isn't decided. `self_update.py` fetches the source and restarts, which only works
without a compiler in between. Until then the Rust server doesn't look for releases; `renar-outside-forges` can ask.

Not there yet: the admin panel with Cloudflare Access, imports and exports.
