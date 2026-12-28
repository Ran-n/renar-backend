<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 17:53:32.681853
+ Revised: 	2026/12/28 09:32:42.286003
-->

# Development guide

[README](../README.md) · [User guide](user-guide.md) · **Development guide** · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · [Data safety audit](data-safety-audit.md)

How to set up, change, test and release the server. New here? Read [Repository layout](#repository-layout), then
[Set up and run](#set-up-and-run).

[Clone](#clone) · [Layout](#repository-layout) · [Set up and run](#set-up-and-run) · [HTTPS](#https) · [Schema](#changing-the-schema) · [Tests](#tests) · [Releases](#releases-and-their-signature) · [Notes](#notes)

## Clone

| Forge | HTTPS | SSH |
|---|---|---|
| GitHub | `https://github.com/Ran-n/renar-backend.git` | `git@github.com:Ran-n/renar-backend.git` |
| GitLab | `https://gitlab.com/Ran-n/renar-backend.git` | `git@gitlab.com:Ran-n/renar-backend.git` |

The browser tests of [renar-frontend](https://github.com/Ran-n/renar-frontend) start this server from a sibling
folder, so clone both side by side.

## Repository layout

| Path | What it is |
|---|---|
| `src/renar_backend/` | The Python server, which the Rust one replaced. It stays until it is removed, and what runs on the developer's PC (signing, backups) is here too: `routers/` (the routes), `catalog/`, `tmdb/`, `openlibrary/`, `wikidata/` and `tvdb/` (titles and where they come from), `media/`, `social/`, `badges/`, `moderation/`, `users/`, and one `*_cli.py` per group of server commands |
| `src/renar_backend/models.py` | The Python server's database tables |
| `alembic/versions/` | Its migrations, up to the revision the Rust server starts from |
| `rust/` | **The server**, in Rust: what Renar's own server runs and releases carry; see [rust-server.md](rust-server.md) |
| `tests/` | The Python suite; `tests/integration/` starts a real server, and `tests/contract/` holds what the Python server answers to about a thousand requests, which the Rust one has to match |
| `scripts/backup/`, `scripts/deploy/` | The nightly backup and the certificate renewal, as systemd units with their timers; `scripts/deploy/server/` has the Rust server's own units |
| `docs/` | These documents, and the legal texts users accept |
| `assets/renar-mark.svg` | The Renar mark in the README, light and dark in one file |
| `assets/breren-logo.svg` | Breren's original logo (README footer) |
| `assets/badges/` | The README's badges (shields.io, see the README's credits) |

## Set up and run

```powershell
uv sync
copy .env.example .env   # then edit SECRET_KEY
```

```powershell
uv run alembic upgrade head   # apply database migrations (first run and after every pull)
uv run be                     # uvicorn with auto-reload, HTTPS when certs/ has a cert
```

## HTTPS

Local development runs over plain HTTP (traffic never leaves the machine /
home network). For TLS, uvicorn supports it natively — no proxy needed:

```powershell
uv run uvicorn renar_backend.main:asgi_app --ssl-keyfile key.pem --ssl-certfile cert.pem
```

A public deployment should get certificates from the platform or Let's Encrypt.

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

The Rust server's schema has gone on without alembic since 2026-12-27: its changes are SQL files of its own
([`rust-server.md`](rust-server.md), "To change the schema"). A migration added here would never reach it.

## Tests

`scripts/ci.sh` must pass before a push to `master`. On the maintainer's PC a git
pre-push hook runs it on the pushed commit, in a clean clone with a throwaway
PostgreSQL server, and refuses the push if it fails. No forge runs it.

```bash
bash scripts/ci.sh         # format, lint and the default test run without tests/test_migration_*.py, up to the first failure
bash scripts/ci.sh full    # before a release: every test under the coverage gate, the timing tests, the security scan
```

Format, lint and the size limits run first, then the Rust server's lint, its tests and
the recorded contract (`rust/scripts/contract_check.py`), and a failure in any ends the run. It needs a Rust toolchain (1.95 or newer) and `cargo install cargo-audit --locked`, which
looks for known holes in the crates; what it lets pass, and why, is in `rust/.cargo/audit.toml`.
The whole default run took 54 minutes on the dev PC while other builds kept it
busy, so its slowest group, the tests of single migrations, runs only in `full`;
without them it takes about 45 minutes, with three workers.
Run it yourself after touching a migration: `uv run pytest tests/test_migration*.py -n 4`.
`tests/test_migrations.py`, which replays every migration, stays in both.

The default test run alone:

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
remove them, usually within ten minutes), then start again. A whole `full`
run reaches that number by itself, so give it a throwaway server started with
`fsync=off`, which clears the files as it goes: put its administrator's address
in `RENAR_TEST_DATABASE_URL` (`postgres://postgres@127.0.0.1:<port>/postgres`)
and `scripts/ci.sh` makes the tests' account there.

`tests/contract/` is not part of any pytest run. It records what this server answers
and checks another server against that, as `scripts/ci.sh` does with the Rust one; its [README](../tests/contract/README.md)
says how. A change to an answer needs the case recorded again.

```powershell
uv run python tests/contract/record.py                       # and again with --profile guarded
uv run python tests/contract/check.py http://127.0.0.1:8000
```

Mutation testing (`mutmut`, config in `pyproject.toml`'s `[tool.mutmut]`)
needs WSL or Linux — it has no native Windows support and isn't runnable
from a plain PowerShell/cmd shell.

## Releases and their signature

**Before the tag**, have GitHub check on Linux what this PC can't: the tests, the server as it is shipped, and real updates
under systemd, the one from the released 0.34.0 included. Push the release's commit, start the workflow by hand and wait
until every job is green. It runs on the newest commit of the branch, so see that it names the release's:

```bash
gh workflow run rust-server.yml --ref master
gh run list --workflow rust-server.yml --limit 1 --json databaseId,headSha,status
gh run watch <databaseId> --exit-status
```

A release attaches `renar_backend-<version>.tar.gz` (from `uv build
--sdist`), its `.b3` (`b3sum`) and its `.minisig` on GitHub and
GitLab. Sign from the release's checkout; the signing key is decrypted in
memory only:

```bash
uv build --sdist
gpg --batch -q -d ~/.release-keys/renar-backend-release-signing.key.gpg | uv run renar-backend-sign sign - dist/renar_backend-<version>.tar.gz
uv run renar-backend-sign verify dist/renar_backend-<version>.tar.gz
# another maintainer, from KeePass:
keepassxc-cli show -s -a Password <db> "renar-backend release signing" | uv run renar-backend-sign sign - dist/renar_backend-<version>.tar.gz
```

**The Rust server's program** goes in the same release, from 0.33.0 on, with its `.b3` and its
`.minisig`. Build it on the maintainer's PC and never sign one that a forge's machine built: servers run it as root
when they update ([why](design-decisions.md#the-rust-server-is-updated-by-a-program-apart-from-it-decided-2026-12-26)).
On Windows, `scripts/build_linux.sh` builds a commit inside a WSL distribution with glibc 2.31, so it also runs on older
systems, and refuses a program that needs a newer one:

```bash
scripts/build_linux.sh v<version>      # HEAD without one; only what is committed is built
gpg --batch -q -d ~/.release-keys/renar-backend-release-signing.key.gpg | uv run renar-backend-sign sign - dist/renar-server-<version>-linux-x86_64
uv run renar-backend-sign verify dist/renar-server-<version>-linux-x86_64
```

It fetches the crates on Windows, builds without a network in a new folder in WSL that it deletes again, and leaves
the program and its `.b3` in `dist/`. Once, prepare the distribution (`Ubuntu-20.04`, or the one in
`LINUX_BUILD_DISTRO`): `gcc` and `binutils`, and in `~/rust195` (or the folder in `LINUX_BUILD_RUST`) the `rustc`,
`cargo` and `rust-std` of the Rust version that `rust/Cargo.toml` names. They are archives at
<https://static.rust-lang.org/dist/>, each installed with `./install.sh --prefix=$HOME/rust195 --disable-ldconfig`.

A release without the three files shows as "Blocked" on Rust servers, and installs nothing.

**Check a download** with
`minisign -Vm renar_backend-<version>.tar.gz -P <key>` (the `.minisig` next
to it). The release public keys (also in the
[README](../README.md#check-a-download)), signing key first (the second, kept only
offline, signs a key rotation):

```
RWTAcOZEC+huyKZs2t/qdB0c/ICCnEtyVUEhmq03hy20bk3AUAlBTrX3
RWSdWd9Evx6J7NrIz0fL6K5FDbtgwzDmNkU/JlH3j35T4Qi+w/Ems1ID
```

**`deploy-prod` is only for a server that still runs the Python one**, and refuses where the Rust server runs. Before
anything changes, its preflight reads only the length and kind of
`SECRET_KEY` in that server's `.env` (never the key) and stops a deploy whose key
the server would refuse at start-up: a placeholder prefix, or fewer than 32
characters (`secret_key.py`). A rollback whose database downgrade refuses
(migration `e8a69e2d19d3` won't narrow `users.total_watch_minutes` while a
total is above 2147483647) stops with that server down and prints the steps to finish
by hand: restore the old code from the backup, `uv sync`, start the service,
and check `GET /` reports the old version. The database stays on the newer
schema, which the old code runs on, since the column is `bigint` and reads as
an integer.

Every alembic migration first checks that the role running it owns every table,
sequence, view, function and type in the schema; if not, it stops before
changing anything and prints the `ALTER ... OWNER TO` statements to run as
a superuser.

## Notes

- Requires Postgres; set `DATABASE_URL` in `.env` (see `.env.example`).
- Alembic (`alembic/versions/`) owns the schema of the Python server only. The Rust server's is made and changed by its own
  SQL files; see [Changing the schema](#changing-the-schema).
