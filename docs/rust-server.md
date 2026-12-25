<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:48.621557
+ Revised: 	2026/12/25 15:40:59.410738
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
    │   └── guard/           limits, bait, bans, who a request comes from
    ├── platform/
    │   ├── settings/        the environment
    │   ├── logging/         the console and the daily files
    │   ├── pictures/        uploaded pictures: checking, cropping, the files
    │   └── database/        connections, the schema, every SQL statement
    ├── outside/             other people's services, one crate each
    │   ├── http/            the client they share
    │   ├── mail/            e-mail, through Brevo
    │   └── turnstile/       the check that a person signs up
    ├── api/
    │   ├── shared/          a request's way in and out; reading and refusing it
    │   ├── service/         the routes of the server itself
    │   └── account/         the routes of `/auth`
    ├── app/server/          the program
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
settings, are in the folder it is started from. It speaks plain HTTP.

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

It logs `answering on http://…` when it is ready. It uses the tests' scratch
database (`RENAR_TEST_DATABASE_URL`, else `reska` on this PC) in a schema of its
own, and refuses any other. [Why it is a program of its
own](design-decisions.md#the-contract-server-is-a-program-of-its-own-decided-2026-12-25).

To port an area: add its requests to `rust/scripts/contract_cases.py`, record
them, add the group to `rust/crates/app/server/tests/it/contract.rs`, and write
the routes until it passes.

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
- Whether someone is a person is only believed when Turnstile's `success` is
  `true` itself.

Not there yet: HTTPS, the admin panel with Cloudflare Access and the other
periodic tasks.
