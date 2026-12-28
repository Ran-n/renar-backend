#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/24 11:33:52.794550
#+ Revised: 	2026/12/28 03:01:13.896715
# ------------------------------------------------------------------------------

# The checks before every push to master, run by the dev PC's pre-push hook (docs/development.md, "Tests"):
#
#   scripts/ci.sh        lint, the Rust server's tests and the contract it must keep, and the default test run,
#                        without the tests of single migrations
#   scripts/ci.sh full   before a release: lint, every test under the 100% coverage gate, the timing tests alone,
#                        then the security scan (needs the network)
#
# The database: the tests' own default (docs/development.md), or, when RENAR_TEST_DATABASE_URL is set, the throwaway
# server whose administrator it names, as the hook does; the tests' account is made there. It is PostgreSQL 17, as on
# the real server: the hook reads the version here, and pg_dump refuses a server newer than itself.
# PYTEST_WORKERS sets how many run side by side (default 4: each holds a full copy of the app).
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

mode="${1:-quick}"
case "$mode" in quick | full) ;; *) echo "usage: scripts/ci.sh [full]" >&2; exit 2 ;; esac
workers="${PYTEST_WORKERS:-4}"

results=()
failed=0
check() { # check <name> <command...>
    local name="$1" started=$SECONDS outcome=ok
    shift
    echo "== $name: $*"
    "$@" || { outcome=FAILED; failed=1; }
    results+=("$name: $outcome ($((SECONDS - started)) s)")
}

stop_if_failed() {
    ((failed)) || return 0
    printf '%s\n' "== results" "${results[@]}"
    exit 1
}

uv sync --locked || exit 1

# The suite runs as `reska`, an account that owns its database and may make others, for the tests of the Rust updater,
# but no more: a superuser owns pg_catalog too, and the ownership check before a migration would find nothing to refuse.
if [[ -n "${RENAR_TEST_DATABASE_URL:-}" ]]; then
    RENAR_TEST_DATABASE_URL="$(
        uv run --no-sync python - <<'PY'
import os

import psycopg
from sqlalchemy.engine import make_url

server = make_url(os.environ["RENAR_TEST_DATABASE_URL"].replace("postgres://", "postgresql://", 1))
with psycopg.connect(server.render_as_string(hide_password=False), autocommit=True) as conn:
    conn.execute("CREATE ROLE reska LOGIN CREATEDB PASSWORD 'reska'")
    conn.execute("CREATE DATABASE reska OWNER reska")
print(f"postgresql+psycopg://reska:reska@{server.host}:{server.port}/reska")
PY
    )" || exit 1
    RENAR_TEST_DATABASE_URL="${RENAR_TEST_DATABASE_URL%$'\r'}"
    export RENAR_TEST_DATABASE_URL
fi

check format uv run --no-sync ruff format --check
check lint uv run --no-sync ruff check
check "size limits" uv run --no-sync pytest -q tests/test_code_limits.py
check "Rust format" cargo fmt --manifest-path rust/Cargo.toml --all --check
stop_if_failed # seconds so far: the long run would only repeat the refusal
check "Rust lint" cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
# A known hole in any crate, or one that is given up, ends the run (cargo install cargo-audit --locked). It needs the
# network. rust/.cargo/audit.toml, which is read from that folder only, has what is let pass, and why.
check "Rust audit" env --chdir=rust cargo audit --deny warnings
check "Rust tests" cargo test --manifest-path rust/Cargo.toml --workspace --locked
# The recorded contract: the Rust server answers what the Python one does.
check "Rust contract server" cargo build --manifest-path rust/Cargo.toml -p renar-contract-server --locked
stop_if_failed
check "Rust contract" uv run --no-sync python rust/scripts/contract_check.py \
    "${CARGO_TARGET_DIR:-rust/target}/debug/renar-contract-server"
stop_if_failed
if [[ "$mode" == quick ]]; then
    # -x: a broken push is refused at its first failure, with the test's name, not at the end of a long run.
    # --maxschedchunk: each worker otherwise takes hundreds of tests at once and finishes them before it stops.
    # Left out is the slowest group. tests/test_migrations.py stays: it replays every migration and compares the result with the models.
    check tests uv run --no-sync pytest -q -x --maxschedchunk 4 -n "$workers" --ignore-glob='*/test_migration_*.py'
else
    check "tests with coverage" uv run --no-sync pytest -q -m "not security and not timing" --cov -n "$workers"
    check timing uv run --no-sync pytest -q -m timing -n 0
    check security uv run --no-sync pytest -q -m security
fi

printf '%s\n' "== results" "${results[@]}"
exit "$failed"
