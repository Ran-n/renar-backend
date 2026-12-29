<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:48.621557
+ Revised: 	2026/12/29 19:45:26.296968
-->

# The Rust server

[README](../README.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md)

`rust/` holds the server that replaces the Python one in `src/`. It answers
the same requests in the same way, on the same PostgreSQL database.

It has every route of the Python server, and takes over its database as it is
([how](#what-is-left)). To the guard, an app asking for any other route is a
scanner walking unknown paths, and its address gets banned.

| Ported | Routes |
|---|---|
| The server itself | `GET /`, `GET /health`, `GET /favicon.ico`, `GET /breren-logo.svg`, `GET /robots.txt` |
| Accounts | all of `/auth`: signing up, confirming an address, signing in, the authenticator, the profile, the password, deleting the account and its web page |
| Pictures people uploaded | `GET /images/{hash}` |
| The catalogue | all of `/catalog`: searching, trending, a title's page, its credits, seasons, streaming services, editions, adaptations and pictures; `GET /streaming/providers` |
| Social | `/users` (search, profiles, following, blocking, reports, their libraries), `/feed`, all of `/media/reviews`, `/comments`, `/notifications` and `/events`; badges are Statistics' |
| The library | all of `/media` (entries, episodes, seasons, rewatches, watch dates and places, own pictures, ratings), `/lists`, `/upcoming` and `/diary`; `/media/reviews` is Social's |
| Imports and exports | all of `/import` (Renar's own exports and TV Time's) and `/export` |
| Statistics | `GET /stats` and the ranking; all of `/badges`, `GET /users/{user_id}/badges`; all of `/premium`; the newest app release and its download; all of `/svc` |
| The panel | everything under `ADMIN_PATH`: signing in, phones, accounts, moderation, invite codes, legal notices, site settings, periodic tasks, usage, app releases and the server's own update, with Cloudflare Access before it when it is set up |
| Upkeep | no route: the periodic tasks, HTTPS, a clean stop, and [the operator's commands](#commands) |

A session is a token the client keeps. There is no route to renew one or to
sign out, in either server: a client checks its token with `GET /auth/me` and
signs out by forgetting it.

## Layout

```
rust/
├── contract/                what the Python server answered, for the tests
│   └── vectors/             values its code made: tokens, hashes, names, settings
├── scripts/                 what writes the contract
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
    │   ├── updates/         the folder through which the server and its updater speak
    │   └── database/        connections, the schema, every SQL statement
    ├── outside/             other people's services, one crate each
    │   ├── http/            the client they share: patience, caches, pictures
    │   ├── tmdb/            films and series
    │   ├── open-library/    books
    │   ├── wikidata/        which film a book became
    │   ├── tvdb/            episodes TMDB doesn't have
    │   ├── leaks/           which episodes got out before their air date, asked through a proxy only
    │   ├── access/          Cloudflare Access: whether a request to the panel came through it
    │   ├── mail/            e-mail, through Brevo
    │   ├── forges/          the newest release of this server, its program and whether it is signed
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
    │   ├── statistics/      the routes of `/stats`, `/badges`, `/premium`, `/svc` and the app's releases
    │   ├── panel/           the routes under `ADMIN_PATH`, and the pages in its `templates/`
    │   └── transfers/       the routes of `/import` and `/export`: archives, both importers, the exporter
    ├── app/
    │   ├── server/          the program
    │   ├── update/          replacing the program with a newer one, or putting everything back
    │   └── upkeep/          the periodic tasks, and what the commands do
    └── tools/
        ├── contract-server/ the same server for `tests/contract/check.py`, with its test-only routes
        ├── fake-service/    a stand-in for an outside service, and for a proxy, for a test
        ├── test-database/   a throwaway schema for a test
        └── test-release/    a release signed with a key that is no secret, for a test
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

Without options it listens at `SERVER_HOST` and `SERVER_PORT`, or on every interface, port 8000. It reads the
[settings](environment-variables.md) from the environment only: a `.env` file
is for whatever starts it to load. The log files, and relative paths in the
settings, are in the folder it is started from.

**HTTPS:** when that folder has `certs/certbot-config/live/api.renar.app/fullchain.pem` and `privkey.pem`, it speaks
HTTPS only, TLS 1.2 or newer, on the same port; with neither, plain HTTP. With only one of them, or files that don't make a
certificate, it doesn't start. They are read once: after a renewal it has to be restarted, as
`scripts/deploy/certbot-renar.service` does, only when there is a new one and only a server that runs: one that an update stopped stays stopped.

**Connections:** at most 2,000 are open at once (`SERVER_MAX_CONNECTIONS`), and 200 from one address (an IPv6 one counts by its first 64 bits);
Cloudflare and proxies on the same computer have no limit of their own. More are closed at once, which the log says once
a minute. The service manager must allow at least as many open files (`LimitNOFILE` of systemd). A connection ends after
30 seconds without a request or with an unfinished head, and after 2 minutes in which nothing of a body comes or nothing
of an answer is taken; a slow one, or a quiet `/events`, stays. Only the upload of an import has a limit in all, half an
hour, which the largest file meets at 1 Mbit/s.

**Periodic tasks:** they begin 15 seconds after the start, each in a loop of its own. `site-task` shows them, and the
table `periodic_task_runs` says how the last run of each went. Every 5 seconds one query reads which are on and how often
(`keep_chosen_tasks`), and a change wakes them: one that was turned on, or whose new interval has passed since its last run,
runs at once.

**What goes on beside the answers** (all the `keep_…` of `run.rs` and the tasks) runs within `renar_upkeep::unending`: when one
panics, that is logged and it begins again 10 seconds later, instead of standing still until the next start.

**Books read most:** Open Library takes up to six seconds for Explore's two lists, and their answers are kept for six hours,
in memory only. So the server fetches both when it starts and every five hours (`renar_api_catalogue::keep_book_lists`),
and 10 minutes after a failure. It isn't a periodic task: it changes nothing in the database and can't be turned off.

**Late seasons:** whoever finishes a series waits 3 seconds for the seasons that aren't known; the rest is in the table
`late_seasons`, and `renar_api_library::keep_late_seasons` fetches and marks it: at the start, when something new is there,
and every minute, each series again every 10 minutes for a day. A new status or count from its owner ends it, and so does a
mark taken off an episode. It can't be turned off either.

**Log files:** both logs have a file a day and are kept for 30 days, by the date in the name. Older ones go at the
start and once a day, also when nothing is written. The values of `token`, `username`, `email`, `q` and `search` in an
address are left out of them.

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
renar-server leak-open "The Amber Tide" 1 4  # an episode that got out before its air date
renar-server admin-unban 203.0.113.9        # then restart the server, which remembers its bans
renar-server badge-backfill [--user 7]
renar-server app-release-list
renar-server app-release-delete 12 [--yes]
renar-server tester-list
```

These are some of them. There is one for each `uv run <command>` of the
[user guide](user-guide.md#server-commands) but the three that run on the developer's PC (`backup-pull`, `deploy-prod`,
`renar-backend-sign`), with the same options and words; a name that is none of them lists them
all, and `renar-server <command> --help` says what one takes. On a new server, once it was started and has its tables,
two of them make the first admin:

```bash
renar-server user-create ada ada@example.com        # asks for the password twice
renar-server admin-grant ada admin
```

What was done goes to standard output; questions, refusals and the log go to standard error. The exit code is 1 when it
was refused and 2 when it was called wrongly. A command logs to the console only, because the daily files are the
running server's. It ends once its letters are sent. A password is typed without being shown, or is the one line a
script sends (`… | renar-server user-password ada`), or made with `--generate-password` and shown once: never an
argument, and never logged.

Four more are for the program itself, and the Python server has none like them:

```bash
renar-server migrate                        # bring the database up to date; back it up and stop the server first
renar-server schema                         # which database this program needs; refuses settings it can't use
renar-server units                          # install the files that run and update it with systemd
renar-server update                         # install the newest release, or put everything back
```

### At the start

When it starts it looks at the database:

| The database | What happens |
|---|---|
| Empty | It gets the tables, and alembic's version table says so |
| At the revision this server needs | Nothing is changed |
| At an older one it knows | The server doesn't start, and says to run `renar-server migrate` |
| At another revision | The server doesn't start; it names both |
| Has tables but no revision | The server doesn't start |

## Keeping it the same

The tests repeat what was recorded, so they need no Python. The scripts that
record do, and start their own PostgreSQL and Python server on 127.0.0.1, with
made-up accounts and no outside services:

```bash
uv run python rust/scripts/contract.py             # every group of requests, or the ones named
uv run python rust/scripts/vectors.py              # tokens, hashes, names, codes, settings
uv run python rust/scripts/unicode_tables.py       # how letters fold
```

A few files were changed by hand afterwards, since the Rust server differs there on purpose, and recording them anew undoes
that. For the logos of `GET /streaming/providers`: the three files of `catalogue/streaming-services` in
`tests/contract/recorded/main`. For the headers of refusals to another origin and of preflights: `rust/contract/origins.json`, and in
`tests/contract/recorded/main` `admin/sign-in/15`, `server/basics/09`, `12` and `13`. For long inputs, quoted in part:
`rust/contract/code_step.json`, and there `comments/reviews/09`, `comments/comments/10`, `library/save-and-list/14`,
`library/custom-pictures/03` and `social/reporting-a-profile/05`. For the command that a panel without an admin names:
`admin/sign-in/01` and `server/app-releases/09` there. For episodes that got out before their air date, which only this
server knows: the fields `shows_leaks`, `next_air_date`, `next_leaked` and `leaked_at`, and the badges `time_traveller` and
`fresh_from_the_future`, wherever an answer there or in `rust/contract/session.json` and `counts.json` has an account, an
entry, a season or the badges, and the forms of one task more in `admin/pages`.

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

GitHub checks on Linux what the dev PC can't (`.github/workflows/rust-server.yml`): lint, tests, the shipped build, and
that it starts and stops as systemd has it (`rust/scripts/stop_check.sh`). It runs for pull requests, by hand and for
branches named `ci/…`.

The contract server logs `answering on http://…` when it is ready. It uses the tests' scratch
database (`RENAR_TEST_DATABASE_URL`, else `reska` on this PC) in a schema of its
own, and refuses any other. [Why it is a program of its
own](design-decisions.md#the-contract-server-is-a-program-of-its-own-decided-2026-12-25).

The contract server never calls an outside service. Its answers of TMDB, Open Library and Wikidata are in
`rust/crates/tools/contract-server/answers.json`, which `uv run python rust/scripts/outside_answers.py` writes from the
same made-up titles the recorder uses.

The tests use the same local database as the Python ones, or the one in
`RENAR_TEST_DATABASE_URL`, each in a schema of its own. Those of the updater end every session of their account in a
database, so each makes a database of its own (`TestSchema::alone`). The account needs the right to:
`ALTER ROLE reska CREATEDB`, once, as an administrator. `scripts/ci.sh` gives it on a throwaway server.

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

- The logos of `GET /streaming/providers` are at `/images/artwork/{id}?size=w92` here, like every other picture. The Python
  server gives their addresses at TMDB, so the reader's device fetched them there.
- `GET /images/{hash}` sends no `ETag`, no `Last-Modified` and no part of a
  file. The address is the picture's own hash and may be kept for a year, so no
  client asks twice.
- A refusal answers at once, and the rest of a body still on its way is read and
  thrown away, up to 20 MB and 30 seconds.
- A body of pictures over 1 MB is read only once the database knows its sender's session (401), and only 2 of an account and
  5 in all at once (503 with `Retry-After`). It has 3 minutes to come in (408).
- A validation error quotes an input of up to 1 KB. Of a longer one it quotes the start of its JSON as a text that ends in
  `…`, and it lists 100 problems at most.
- The panel names this server's commands (`sudo renar …`) and its settings (`/etc/renar/renar.env`).
- The panel's list of users and its charts of calls show a moderator no link to what only admins may do.
- The panel's answers have no CORS headers and its preflights aren't approved, whatever `CORS_ORIGINS` lists.
- Bans and limits come before the refusal of a foreign `Origin`, and that refusal and the answers to preflights have the
  security headers. A preflight itself isn't counted, since a browser sends one before each request that is.
- Another e-mail address needs `current_password`, and `code` with an authenticator: in `PATCH /auth/profile` and in
  `/auth/change-unconfirmed-email-session`. A missing or wrong one is a 400. Then one code goes to the new address, none to
  the present one, which gets a letter once it was replaced. The Python server asks the present address first and ignores
  both fields.
- Turning an authenticator on ends every other session. A sign-in or a password change under way at that moment is refused
  (401), since it showed no code.
- An address in `EXEMPT_IPS` that is none stops the start, with a message that names the setting.
- An answer of TMDB over 8 MB, or with a field of another type than it documents, counts as TMDB being unavailable
  (502). The Python server reads any size, and some wrong types.
- A date an outside service writes in the compact or the week form (`20190102`, `2019-W01-3`) counts as missing.
- A `poster_url` of a catalogue's site that isn't a picture this server can show (`https://image.tmdb.org/t/p/abc.jpg`) is left
  out when a title is added, like any other site's. The Python server stores it, and nobody sees a poster.
- Making a title that others keep making at the same moment answers 503 at the end, not 500.
- An e-mail address whose domain has an `xn--` part that can't be decoded is refused with other words.
- An address kept for special uses, which the Python server can store for an operator but not send, is sent by
  `/auth/me` instead of answering 500.
- What counts as a letter in the name before an e-mail address (`Ana <ana@example.com>`) follows Rust's tables, which
  differ from Python's in a few rare scripts.
- `titles.updated_at` is set on every write to a title, also when nothing in it changed, except when
  only its name was to be written.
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
- Every catalogue is asked before an entry is held. An edition or an ISBN that can't be had, or that is another book's, is
  found out before the entry is linked to a catalogue title in the same request, so a refused change changes nothing. An
  entry deleted twice at the same moment answers 404 to the second request.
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
- A body over 1 MB is read for one route of the panel, the upload of an app release, and only from a full session or
  the right token. The Python server lets a signed-in browser send 200 MB to any page of the panel.
- That upload is refused for its session, role or token before the form is read, so a broken form from a stranger is a
  401, not a 400.
- A moderator can't act on an account with a role however its number is written. The Python server's check misses
  `5.0`, which its routes take for 5.
- The uses of an invite code and the parts of a version are digits 0 to 9 only.
- Letters outside ASCII are written as they are in the panel's confirmation questions, not as `\u00e9`.
- The settings page's "About" lists the crates this server is made of, and tells a git checkout from a release by the
  folder it is started from.
- A failed run of legal notices says what went wrong without the name of a Python class.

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
- JSON may have at most 100,000 values. More are answered like JSON nested too deep (400).
- For a path or a method no route has, the length of the body doesn't matter: the answer is 404 or 405.
- When the password changes while an authenticator is being set up, none is: the answer is the 401 of a wrong password,
  or of an expired sign-in, and the panel begins again. The Python server turns it on first.
- One picture is decoded at a time; more wait, up to 3 of an account and 10 in all (503 past that). One with 16 bits a colour is refused as too large (422) from 25 million
  pixels on, or 33 without transparency: it takes as much memory as one of 50 million otherwise.
- With 20 catalogue pictures that aren't kept on their way at once, the next gets the 502 of a catalogue that is away.
- [Connections](#running-it) have limits: how many, and how long one may stay quiet.
- An upload is refused for its sender (401, 403) before it is read, so a form that is also malformed isn't answered
  with 400. Its second upload is refused (409) as soon as it begins, and all uploads coming in at once may take
  800 MB on the disk (429 past that). One that isn't in after half an hour is ended (408), so that a few slow ones can't
  keep that room for good.
- A body sent to `/import` that isn't a form in parts, so has no file, may take 1 MB (413), and the start of a part
  1 MB (400). The Python server reads up to 210 MB of either.
- A 7z archive packed with anything but LZMA, LZMA2, the x86 filter or nothing is damaged (422). Those are what
  exports are packed with; the Python server unpacks a dozen more.
- One entry, comment or other row of a Renar export may take 8 MB of JSON, and one row of a TV Time table 8 MB. The
  Python server has only its limits for a whole file.
- A picture in an export may take 10 MB; those of an export take less than one.
- A TV Time table that is there twice is refused only if it is one the importer reads.
- A TV Time archive has the same minute to be read as a 7z, and what was imported of its episodes and rewatches is kept
  entry by entry, so an import that fails halfway keeps all it did until then.
- Each row of a library is one transaction, with the episodes counted, the status and the date of the last watch, so an
  import that is broken off leaves every entry right
  ([why](design-decisions.md#each-step-of-an-import-leaves-what-it-writes-right-decided-2026-12-28)). The Python server puts
  the dates right at the end.
- A series' number in a TV Time table is a number: `0100` is the series `100`.
- `NaN`, half of a surrogate pair or nesting without end in an export's JSON makes the file damaged or its row
  unusable, wherever it is. The Python server takes some of it.
- Films of one name in a TV Time export are told apart by their year, so "Dune" of 1984 and of 2021 stay two. Rows of one name
  and one id are one film, whose year is the first that any of them has. A film whose rows have no year is the only
  one of its name, if there is only one. A year before 1870 or after 2100 is none: `0001-01-01` is how TV Time writes that it
  has no date, and a watch with such a date counts as one without. What has only a name, a comment or a
  special, goes to the one that was watched. Two that TMDB doesn't know become one all the same, because a title without a
  number goes by its name alone. The Python server makes one of every name.
- The search for editions passes a book that Open Library fails on, and looks for it again after all the others. It and the
  refresh of links, which asks Wikidata, Open Library and TMDB, stop after three failures in a row. The Python server's stop
  at the first.
- Publishing the same app release again puts its file back when that is gone or cut short.
- A film or series TMDB finds without a name keeps the name in the file. It ends the Python server's import.
- A series known only by its number at TheTVDB can't always be given its TMDB number: another title has that, or, for a
  series of the export itself, other people use the title. What the file's owner has on the old one (its place in a list,
  a review, comments nobody answered) then moves to the one with the TMDB number. The Python server leaves it there,
  so a list can have both, unless they follow the series.
- An import that fails names at most 20 titles nobody knew, as one that ends well does.
- An export's pictures aren't packed again, because a JPEG gets no smaller, and each file is a block of its own, so
  that an import unpacks only what it wants. Either server reads the other's exports.
- `site-setting` checks the one setting it changes. The Python command checks all of them, so an old value outside its
  bounds keeps every other from being changed.
- `admin-grant` looks at whether the account is banned or about to be deleted while it holds it, so a ban at the same
  moment is seen or waits.
- A change of a role or an authenticator is logged with the account's number, not its name.
- Where a command names another, it leaves `uv run` out.
- The page of server updates shows no code path and no folder's state, because a built program has neither: its source
  is always "signed release", and `log_path` in the answer of `POST /admin/update` is the command that shows the log. An
  update that found nothing newer, or refused a release, says so with banners of their own.
- With no updater installed, the page says so and asks no forge.
- A new invite code has 16 characters, not 14, and begins with a letter or a digit. The commands take an older one that
  begins with a dash as it is; the Python ones need `--` before it.
- When the site settings are refused, the page still has what was typed, unless somebody else changed them meanwhile. The
  Python server's shows the stored ones. A value that no form would send is a JSON error in both.
- The daily search for unmatched titles looks for a series with a number at TheTVDB by that number and by its names
  there. The Python server also uses the name it is stored under, which may be what somebody's file says.
- An IPv6 address counts by its first 64 bits wherever addresses are counted, limited or banned
  ([anti-abuse](anti-abuse.md)). The Python server counts each address by itself.
- Names that differ only by spaces are the same name, and addresses whose letters outside ASCII look alike are the same
  address (`email_key`).
- Signing in, the panel and the commands read an address as the sign-up does. The Python server only makes it small there.
- Changing one's address to one that is taken uses up one of the three codes in five minutes, so the fourth is a 429.
- Finishing a series answers after 3 seconds at most, with the episodes known by then. The others are marked afterwards, and
  the live event `library_changed` says so. The Python server answers when it has all. The other answers that need a
  catalogue's episodes or details of a title that was picked (adding one, marking an episode, `/upcoming/history`)
  wait as long at most, and the rest is fetched after them.
- A film that was graded before it was watched has its watch when its owner says so, or on the day in an import of
  TV Time's. In the Python server it stays at the moment of the grade.
- A name that somebody gives up by changing it is kept from others as long as a deleted account's
  ([why](design-decisions.md#a-name-given-up-by-renaming-is-kept-for-who-had-it-decided-2026-12-27)). In the Python server
  it is free at once.
- A name with a letter that counts as `@` (`＠`, `﹫`) is refused like one with `@`.
- An import stops when its account is banned, and says so. The Python server's goes on to its end.
- An import has a most of titles, comments and time, asks a catalogue that doesn't answer three times in a row nothing
  more, takes a watch from the future for one without a date, and tells the account's other sessions when it ends
  ([why](design-decisions.md#an-import-has-a-most-of-everything-also-of-time-decided-2026-12-28)).
- An export gives a series' number at TheTVDB too (`other_ref`), and an import finds it by that. A name never leads to an entry
  that another row of the file is about
  ([why](design-decisions.md#export-format-3-titles-by-neutral-source-and-ref-older-exports-refused-decided-2026-12-10)).
- An episode that its catalogue no longer lists goes from the title, and a series that gets its TMDB number gets TMDB's
  list instead of TheTVDB's
  ([why](design-decisions.md#episodes-a-catalogue-takes-back-and-episodes-another-one-lent-decided-2026-12-28)). In the
  Python server both stay.
- The episode after the last one watched is never a special, and is found also when the last one watched isn't listed.
- An episode can be marked from its day on by the caller's clock (`X-UTC-Offset`), or by UTC if that day begins sooner, and
  the season and the series are complete by that same day. The Python server goes by UTC only.
- A finished series whose owner takes the mark off an episode is unfinished also when they have marks on episodes it no
  longer lists. In the Python server those stand in for it.
- Somebody else's streak goes on or not by the clock of their newest watch. The Python server judges it by the reader's.
- `lang` works in six more routes ([API](api.md)): `/upcoming`, `/upcoming/history`, `/lists/{id}`, `/media/keys`, `/feed` and
  `/users/{id}/media`. The Python server doesn't look at it there.
- The log names whoever acts in the panel by the number of their account.
- The number of a time something was watched (`event_id`) may be larger than four bytes hold. One that is larger and that nobody has
  answers 404, not 422.
- What a catalogue changes of a title, its length or that the show ended, reaches the watch time and the status of those who have it
  some 5 seconds later, not at once.
- The sign-ins and the daily requests that the panel and `user-list` count are those of the last 400 days.
- Of the 8 codes a day to one address, one account that hasn't proven it gets 3, and all that want to move there 3
  ([why](design-decisions.md#mailed-codes-are-counted-in-their-own-table-decided-2026-12-28)). A move to an address that was
  taken meanwhile is called off when its next code is asked for (409). The Python server mails it there all the same.
- The panel's list of comments counts as likes what the app does: no dislikes, and nobody who is suspended. The Python server
  counts every reaction there. With more than about 50,000 comments the number of all of them is estimated and says "about".
- A periodic task that is turned on, or gets another interval, follows within 5 seconds. In the Python server it does
  when its present wait ends.
- **`GET /t/{title_id}`**, a title's page for everyone, is only here. The Python server answers 404.
- **`GET /badges/streak/days`**, the days behind the daily streak, is only here too. The Python server answers 404, and the
  app then shows no calendar.
- **Episodes that got out before their air date** ([why](design-decisions.md#episodes-that-got-out-before-their-air-date-decided-2026-12-29)),
  with their setting, fields, badges, panel page, commands and periodic task, are only here.

## Changing it

An area is a crate with its routes, one module of `rust/crates/platform/database/src/` for its SQL, and a file of its
name in each of `app/server/tests/it/` and `platform/database/tests/it/`.

| Area | Routes | SQL module | Contract areas |
|---|---|---|---|
| Accounts | `api/account` | `accounts.rs` and its neighbours | `accounts` |
| Titles and the catalogue | `api/titles`, `api/catalogue` | `titles/` | `catalogue` |
| Library | `api/library` | `library/` | `library`, `lists` |
| Social | `api/social` | `social/` | `social`, `comments`, `notifications` |
| [Statistics](#statistics) | `api/statistics` | `statistics/` | `stats`, `premium`, `server` |
| [Transfers](#transfers) | `api/transfers` | `transfers/` | `transfers` |
| [Panel](#panel) | `api/panel` | `panel/` | `admin`, `moderation` |
| [Upkeep](#upkeep) | `app/upkeep`, `app/server` | `upkeep/` | none |

### To add or change a route

1. Its recorded cases are in `tests/contract/cases/`, and `tests/contract/uncovered.json` says what they don't reach.
   As long as the Python server runs, both answer the same; what differs on purpose goes in
   [Where it differs](#where-it-differs).
2. Add it to its crate's `routes()`, in the order the Python router has them: the first route that fits a path
   wins, across areas too (`app/server/src/run.rs`). `every_route_can_be_reached` in `app/server/tests/it/start.rs` fails when one is hidden by another.
3. Put its SQL in its own module, as methods of `Work`. The module is public, so its types need no line in `lib.rs`.
   A number from a request that has no upper limit in Python is read with `Whole::any()` and bound as
   `$1::bigint::integer`: one too large is then refused by PostgreSQL and answered with the same 422.
4. Run the cases of its area, then write tests for what the cases don't reach: two requests at once, someone
   else's things, a service that is away.

```bash
uv run python tests/contract/check.py http://127.0.0.1:8011 --area library
```

A piece two areas need goes in a shared crate. These are there:

| Need | Use |
|---|---|
| Reading and refusing a request | `renar-api-shared`: `Fields`, `Text`, `Whole`, `Choice`, `List`, `Nested`, `ApiError`; `Page` for `limit` and `offset`; `Asked::utc_offset` for the caller's clock |
| Who asks | `App::signed_in` |
| The title a request names, by number or by name | `renar_api_titles::NamedTitle` (`title_query.py`); `hold_title` before something points at it |
| An entry in an answer | `Work::entry` or its own query, `Work::sheets`, then `EntryOut::of`; `for_others` when the reader isn't its owner |
| An edition in an answer | `EditionOut` |
| Refreshing a title, its episodes, a book or its links | `renar_api_titles`: `current_details`, `sync_series` (its details first when nobody knows how many seasons it has; `try_lent_again` before it asks for a lent list however lately that failed), `sync_seasons`, `sync_announced_seasons`, `ensure_seasons`, `read_book`, `refresh_links`; for a request, `details_in_time` and `sync_for_an_answer` with one `patience_ends` |
| The names of titles in the reader's language | `renar_api_titles`: `language` reads `lang` from a query, `translated` gives the names and has 15 of the missing ones fetched after the answer |
| Making or joining titles | `Work::find_or_create_title`, `fill_title`, `merge_titles`; for a row of a file `title_for`, which never joins two |
| Making an entry, marking episodes, grading | `Work::add_entry`, `mark_episodes`, `follow_watches`, `grade`, `add_first_watch`; take `lock_entry` first |
| A notification | `Work::notify`, then `App::events` to say so once it is committed |
| Telling a person's open apps | `App::events` |
| After a watch changed | `App::watched`, once it is committed: it wakes what listens and returns at once. The badges are worked out after the answer, and the live event `badge_earned` tells the app |
| Something a change of a title means for everyone who has it | Never in the transaction that changes the title: note it, and have `keep_shared_out` do it in steps, as `Work::settle_entries` and the triggers of `0004_shared_out_changes.sql` do |
| Work that holds very many rows, or takes them in another order | `Database::begin_giving_way` within `patiently`, which tries again: see [the order of locks](#the-order-of-locks) |
| Work for after the answer | `App::later` |
| Whether a periodic task is on, and how often | `App::chosen_task`, which also wakes whoever waits when that changes |
| Decoding a picture | `App::read_upload` for what an account sent, or `App::decode_for` around `normal_jpeg`; `App::decode` waits without limit, for work of the server's own; hold no transaction meanwhile |
| Changing what someone just proved a password for | `Work::lock_account` first, and compare `password_hash`; `Work::change_password` gives the moment sessions must be newer than |
| A file as an answer | `file_answer`, or `file_body` for a part of it |
| Work that must not stop when the caller hangs up | `App::to_the_end` |
| A body over 1 MB | With pictures, read into memory: `Route::with_pictures()`, 20 MB, which checks the session and takes a place. A file, written to the disk as it comes: `Route::long_bodies(most, may)`, where `may` says who, before the body is read (`App::has_token`, `App::may_upload_to_panel`), and the route asks the database before it reads; `FILES` is 210 MB |
| A picture someone sends, or one the catalogue offers | `App::keep_picture`, `drop_pictures`; `renar_api_titles::download_artwork`, or `insist_on_artwork` for work that can wait. From the first to the second in `App::to_the_end`, with the row it hangs on held and everything that can be refused checked before |

Never hold a transaction while an outside service is asked: read, let go, ask, begin another. The one exception is the
e-mail about changed legal texts (`legal/run.rs`), which holds the account's row of `legal_notices` so that two runs never write
to the same person.

### The order of locks

Two transactions that take the same rows in opposite order block each other, and the database ends one of them. So
everything takes them in this order, and several of a kind by number (`ORDER BY id`, in a statement of its own before an `UPDATE` of many):

1. the entry (`media_items`, `Work::lock_entry`)
2. the account (`users`)
3. the title (`titles`)
4. counts that many share: `title_trackers`, `episode_rating_aggregates`, `title_episode_counts`, `follow_counts`, `badge_dues`, and last `endpoint_totals`

- **Triggers count too.** Writing a watch or an entry's status writes the account, a grade writes the title, a call writes the
  totals of its route.
- **Whoever holds a title takes no entry and no account of others.** A refresh writes down what they are owed or that they have to
  be looked at, and `keep_shared_out` does it. Adding a title to one's own library holds the account and then the title, and
  makes the entry last: nobody holds a new one, but it waits for another entry that is being moved to that title, by who
  holds the account.
- **An answer that names many titles** (`Work::see_screens`, `see_books`) looks first which are to be written, and holds
  those by number before it writes them. The order of the catalogue's keys is another one.
- **An import** takes the entry it finds, then the account, then the title. For a new entry it holds the account before the
  title, and lets both go when the account turns out to have the title already. TV Time's gives way besides. The titles
  of an import's comments are held together, by number, and so are the comments that its answers go beneath
  (`Work::hold_titles`, `hold_answered`), up to 200 of either in a transaction.
- **The links of a title** (`refresh_links`): each title at the other end that nobody has is made in a transaction of its own.
  They are held together, by number, only once all have one.
- **Companies, networks and people** are written by their catalogue's number, and only those that are new or changed.
- **What moves an entry between titles** holds both first, by number (`Work::lock_titles`), after the entry and the account.
- **Publishing and deleting an app release** take turns with a lock of the process (`CHANGING` in `releases/store.rs`), because
  the file goes with the row. Both go to their end when the caller hangs up. It is taken before a connection. The command `app-release-delete` is another process and
  doesn't wait for it: don't publish the same file meanwhile.
- **Whoever deletes a comment** first holds its whole branch, by number: every reply beneath it, the placeholders above it,
  which may go with their last reply, and the first comment over those that somebody wrote (`Work::hold_branches`). It lets
  go and looks again until nobody has answered meanwhile. Holding the replies first and the placeholders afterwards went up and
  down a thread, and two deletions in one could block each other.
- **What can't follow the order gives way**: `merge_titles` holds two titles and then their last 250 entries, deleting an
  account, whoever asks for it, holds the account first, and an import that moves what somebody has to another title
  (`Work::move_own`) learns which entries those are when it holds the titles. They use `Database::begin_giving_way`, which stops with
  `Failure::gave_way` before the database would end a request.

### To change the schema

`migrations/baseline.sql` never changes again. A change is a file beside it, `0001_what_it_does.sql`, and a line in
`MIGRATIONS` (`platform/database/src/schema/history.rs`) with its revision, which is the file's name without its end, at
most 32 characters. It is only SQL, without `BEGIN` or `COMMIT`: all the changes a database lacks are made in one transaction.
It has no way back: the updater restores a dump.

One change needs Rust besides: after `0008_account_keys`, `schema/keys.rs` makes the `email_key` of the addresses that aren't
ASCII, in the same transaction. It also refuses a database with two accounts whose names or addresses count as the same now,
and says their numbers: rename one of them with the version you had (`renar user-edit`), then update again.

The Python server doesn't start on a database with any of these changes: alembic doesn't know their names.

`0010_large_numbers` writes `episode_watches`, `watch_events` and `status_changes` anew with numbers of eight bytes, which takes as long as
copying them and as much disk, once (all the changes took 14 s with two million rows of each of the first two). `0017_fresh_statistics` has PostgreSQL look at the tables that those before it filled (`ANALYZE`): one
that fills a table adds it to that list, or to one of its own.

`0020_badge_ladder` changes the badges held to the new levels, and has everybody's history read once more afterwards, while the server
runs: up to a thousand accounts a minute, or all at once with `renar badge-backfill`. Until then a shelf lacks the lower levels.

An index on a table of millions of rows takes seconds to build, and the server is stopped meanwhile (18 s for the first
six changes with a million accounts and 1.5 million entries, and up to a minute and a half more on a busy computer for
`0008_account_keys`, which writes the accounts anew; one second for all of them on a database of the size of today's). Where that is too
long, build it before the update, while the old server works: the same `CREATE INDEX` with `CONCURRENTLY` and the same
name. The change says `IF NOT EXISTS`, so it finds it made. One that failed halfway is still there, marked invalid and used by
nobody, so each change drops an invalid one of its name first and makes it again. Triggers and small tables take a moment whatever the size, except
the first count of trackers (0.6 s for 1.5 million entries).

`0002_name_search` needs the extension `pg_trgm`. Who owns the database may add it (it is a trusted extension) as long as
PostgreSQL's contrib package is installed; otherwise the migration is refused, with the command to run as an administrator.
A database restored after a failed update keeps the extension, which harms nothing.

### Statistics

What other areas call:

- **Panel:** publishing, listing and deleting app releases are `store_upload`, `all_by_platform` and `delete` of
  `renar_api_statistics::releases`.
- **Upkeep:** the badge backfill command calls `renar_api_statistics::badges::evaluate` with
  `Telling::Nothing`, one account at a time. It always reads the whole history; a watch only has what is new looked at
  (`badges/news.rs`).

### Transfers

What other areas call, and what they should know:

- **Upkeep:** the regular clean-up calls `renar_api_transfers::purge_expired_exports` and `drop_lost_exports`; whoever deletes an account calls
  `delete_export` for its file, once the account is gone. `run.rs` calls `sweep` before the first request: it deletes
  the folders that imports and exports of a killed server left in `<media>/transfers/`. `renar_api_statistics::releases::sweep`,
  beside it, deletes the parts of uploads (`.incoming-…part`, `.upload-…part`) in `<media>/app-releases/`.
- **Badges and statistics:** an import of another service counts for the badges of what is seen on air, worked out once it ended and
  without telling (`importing::restamp`); a Renar export gives none, and the statistics are counted when
  they are asked for, so nothing is called after one.
- **A file speaks for its owner only.** Titles and authors are everybody's, so an import gives a title a catalogue's
  number only when nobody else has an entry, a comment, a review or a list item on it and no other title has the number.
  Otherwise what its owner has there moves to the title with the number (`Work::move_own`), except a comment of theirs
  that others answered, and the two titles are never joined. An entry keeps all its watches, also those of episodes the
  other title lacks, which stay in its history but don't count towards finishing it. If its owner has an entry on that title too, that one stays and the other goes with its watches, as
  when the server joins two titles; the file's own watches are then added to it. A series in a list only is given its
  number whoever uses it, since TMDB itself ties the two there.
- A match by the file's name says nothing about the number the file gives, so that isn't stored. When TMDB doesn't know a
  series, or is away, the file finds it again by its name among those of its owner that have no number at TheTVDB. A name
  that TMDB spells in another way isn't found then, and the series is there twice.
- Author ids in a file aren't read, and a title takes its catalogue's name as soon as its details arrive; a book's page
  is enough for that.
- **Exports** hold JSON and pictures, no table a spreadsheet would open, so no cell can be run as a formula.
- How archives are read, and why in the server itself, is in
  [Design decisions](design-decisions.md#archives-are-read-in-the-server-itself-decided-2026-12-25).
- `rust/scripts/python_export.py` writes the export, packed as the Python server packs one, that a test imports.

### Panel

What to know when changing it, and what other areas call:

- `api/panel/src/roles.rs` says what a moderator may open; everything else is for admins. A route also needs a line in the
  table of `app/server/tests/it/panel/roles.rs`, or a test fails.
- What a person wrote is escaped by the templates. `templates/` is askama's: a filter that turns that off stands only
  on markup the server made itself.
- `uv run python rust/scripts/crate_licences.py` writes `api/panel/data/crates.json`, the list "About" shows. Run it
  when `Cargo.lock` changes: a test compares them.
- What an admin does is a method of `renar_api_panel::Acting`, which knows the server and who acts (`Actor`: the account's
  number for the log, its name for the decisions people read), and no request:
  `ban`, `delete_account`, `edit_account`, `set_password`, `grant_premium`, `judge_verified`, `add_invite`,
  `change_invite`, `change_settings`, `switch_perk`, `resend`, `tell_everyone` and so on. `Judge` decides on comments,
  reviews and reports. The [commands](#commands) call these with `shell` as the name. `grant_role`, `revoke_role`,
  `reset_authenticator` and `create_account` are only the operator's: no page has them. A banned admin never counts
  as one that is left when another is banned, deleted or loses the role.
- The least a setting may be is in `settings/fields.rs`. One stored from before it had that least may stay when the page is
  saved. The page carries a fingerprint of the settings it was loaded with, and is refused (409) when they changed since.
  A refused save (409, or 422 for a value that can't be) answers with the page and the reason above it.
- A pairing code ends with the password, the role or the authenticator it was made under, also when a
  [command](#commands) changed them.
- `/admin/update` only asks: the button writes `asked/now` in the updater's folder (`UPDATE_DIR`), and the page reads
  what the updater wrote there (`renar-platform-updates`). It asks the forges for the newest release to show it; the
  updater asks them again and takes nothing from the page.

### The updater

`renar-server update` is `app/update`. [Why it is made this way](design-decisions.md#the-rust-server-is-updated-by-a-program-apart-from-it-decided-2026-12-26),
and [how to install it](user-guide.md#install-the-rust-server-on-linux), are told elsewhere. What to know when
changing it:

- `engine.rs` has the order of the steps. What it does to the computer goes through the trait `Machine`: `Host` is the
  real one, and the tests have one that fails or dies at any step they name.
- Two versions meet in an update: the installed one leads it, and calls the new one with `schema` and `migrate`. After
  one that was cut off, either may be the one that finishes it. So the names in `schema`'s answer, in `journal.json`
  and in `status.json` are only ever added to, and `migrate` keeps its meaning.
- `schema` reads the settings when `DATABASE_URL` is set, and fails when `migrate` would refuse one. The updater calls both with its own
  environment, `schema` while the server still runs, so a setting that only the new version refuses stops nothing. It
  checks no more than `migrate` does: what `systemctl edit renar-server` adds isn't in that environment, and a check of
  `SECRET_KEY` there could refuse a good update.
- The files for systemd are in `scripts/deploy/server/` and travel in the program (`units`).
- `PostgreSQL`'s programs run as the account `renar-postgres`, which can't open the updater's files: it gets them open,
  as standard input and output (`postgres.rs`). A new use of one of them goes through `Postgres::program`, never through
  a `Command` of its own.
- When the server speaks TLS with the database is decided in `platform/database/src/address.rs` alone. The programs get
  the outcome as `sslmode=` in their address, so they never decide for themselves.
- Its tests run `pg_dump`, `pg_restore` and `psql` from the `PATH`, which have to be as new as the database, and new
  enough for `\restrict`. They run them as themselves; only the job on GitHub changes the account.
- A real update under systemd runs in the job `update` of `.github/workflows/rust-server.yml`, with
  `rust/scripts/update_check.sh`: no test on Windows can tell whether the units allow what the updater needs.
  `released_update_check.sh`, beside it, has the released 0.34.0 lead the update to this build. Its signature is checked, and
  then the public key in it is changed for the made-up one, because it installs only what the real key signed.
- `renar-update-recover.service` tries every two minutes for as long as `journal.json` is there. It has no limit, because
  the server may be away until it is done.
- An update replaces the program only. The units and `/usr/local/bin/renar` stay those of the version that installed them
  until somebody runs `units --replace`, so a server updated from 0.34.0 still has its recovery unit, which gives up after 20
  attempts. When a release changes one of them, the user guide's section about it ends with that command.

### Upkeep

What others call or need to know:

- **Panel:** `renar_platform_database::upkeep` has the list of tasks with their names, headings and usual intervals
  (`TASKS`, `INTERVALS`), the statements that switch them, and `lift_bans`.
- **Transfers:** the export of an account is `media/exports/<id>.7z`, deleted with its row by `renar_api_transfers::purge_expired_exports`,
  every 6 hours. `drop_lost_exports` then deletes files over an hour old that have no row.
- **Pictures:** `title_gc` also deletes pictures that hang nowhere and files without a row (`App::sweep_pictures`). A new column that
  points at `images` gets an index and a line in `hangs_nowhere!` (`platform/database/src/pictures.rs`), or its pictures are deleted.
- **What is kept for a time:** `email_confirmation_cleanup` forgets mailed codes a day after they expired, `account_purge` sign-ins
  and daily request counts after 400 days, the check for new episodes what it told 30 days ago. Notifications are kept.
- **Lists of what waits** are kept by triggers, so a task never looks for its work in every entry: `unguessed_books` (books whose
  edition nobody looked for; `put_off_book` puts one that failed behind the others), `unsettled_titles`, `unsettled_accounts` (whoever turned `shows_leaks` on or off), `owed_watch_minutes`, `new_lengths`, `accounts_to_recount`.
- **A new task** needs an entry in `TASKS` and one in `app/upkeep/src/run.rs`; a test fails when one is missing.
- **A new command** needs an entry in the `COMMANDS` of a file in `app/upkeep/src/commands/`; a new file of them, one in
  `AREAS` (`commands.rs`). A test compares the names with those of `pyproject.toml`. What changes something calls
  `Called::acting`, which reads the site's settings first, because no server runs in a command to keep them fresh.
  `Command::run` waits for the letters; one that shows what became of them waits for `App::settled` itself.

## What is left

These stay in Python, because they run on the developer's PC: signing a release (`release_sign.py`), fetching backups
(`backup_pull.py`, `backup_remote.py`) and deploying (`deploy_*.py`).

**`deploy-prod` is still for the Python server**, and prod runs this one now (the service `renar-server`): the command asks
systemd and refuses there. Updates go through the button or `sudo renar update`. Once changed, it can be the second way, for a release that the button
can't install, such as one that needs a new setting in the same restart:

- Steps 1 to 4 (archive, checks, dump, upload) and 6 to 9 (swap, `uv sync`, alembic, start) are the updater's now. What
  is left is: put the change in `/etc/renar/renar.env`, run `systemctl start renar-update`, show its journal, and check
  that `GET /` says the new version. The updater goes back by itself. The old version ignores a new
  setting, but a changed value has to suit it too, or going back wouldn't start.
- `SERVICE` is `renar-server`, the folder is `/opt/renar`, and the settings aren't in a `.env` beside the code
  (`secret_key_shape` reads that one).
- A release that isn't on a forge can't be installed that way. If that is ever needed, the updater gets an option for a
  folder with the three files, checked like any other.

**Prod has moved** to this server. Another one that still runs the Python server moves by hand the same way: install as the
user guide says beside it, copy the settings, `admin.key` and `media/`, stop `renar-backend`, start `renar-server` on the
same database, which is taken over at alembic's newest revision. **From 0.35.0 on there is no way back to the Python server
on that database:** the update makes this server's first own changes, alembic doesn't know them, and the Python server
doesn't start. Only a dump from before the update brings it back. Prod speaks HTTPS
itself on every interface, so there `renar.env` says `SERVER_HOST=0.0.0.0` and `certs/` is in `/var/lib/renar`.

