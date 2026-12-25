#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:46:52.381318
Revised: 2026/12/25 14:35:56.467412

Makes the Rust server's baseline schema from today's migrations, or checks that it still matches them.

    uv run python rust/scripts/baseline.py          write crates/platform/database/migrations/baseline.sql
    uv run python rust/scripts/baseline.py check    fail when it differs from what the migrations build now

A throwaway database is brought to alembic's head and dumped: the schema, and the rows the migrations themselves put
in. Schema names are left out, so the file builds in whichever schema the connection works in, like alembic does.
"""

import os
import re
import subprocess
import sys

from throwaway import RUST, Cluster, cluster, kept_header, migrate

BASELINE = RUST / "crates/platform/database/migrations/baseline.sql"
_BUILT_BY_BASELINE = "from_baseline"
# Tables alembic's migrations fill; alembic_version is stamped by the server itself.
_FIND_FILLED = """
SELECT c.relname FROM pg_class c WHERE c.relnamespace = current_schema()::regnamespace AND c.relkind = 'r'
AND c.relname <> 'alembic_version'
AND (xpath('/row/n/text()', query_to_xml(format('SELECT count(*) AS n FROM %I', c.relname), false, true, '')))[1]::text
    <> '0' ORDER BY 1;
"""


def _dump(db: Cluster, schema: str, *options: str) -> str:
    command = [
        str(db.programs / "pg_dump"), "-h", "127.0.0.1", "-p", str(db.port), "-U", "postgres", "--no-owner",
        "--no-privileges", f"--schema={schema}", *options, "postgres",
    ]  # fmt: skip
    env = {**os.environ, "PGCLIENTENCODING": "UTF8"}
    return subprocess.run(command, env=env, capture_output=True, encoding="utf-8", check=True).stdout


def _portable(dump: str, schema: str) -> str:
    """The dump without its session settings, comments and schema names."""
    skipped = re.compile(
        r"^(--.*|SET .*|SELECT pg_catalog\.set_config.*|\\(un)?restrict .*|CREATE SCHEMA .*)$\n?", re.M
    )
    text = skipped.sub("", dump).replace(f"{schema}.", "")
    return re.sub(r"\n{3,}", "\n\n", text).strip() + "\n"


def _statements(db: Cluster, schema: str) -> str:
    filled = db.sql(schema, _FIND_FILLED).split()
    tables = [f"--table={schema}.{name}" for name in filled]
    built = _portable(_dump(db, schema, "--schema-only"), schema)
    rows = _portable(_dump(db, schema, "--data-only", "--column-inserts", *tables), schema)
    return f"{built}\n{rows}"


def _write(statements: str) -> None:
    text = kept_header(BASELINE) + statements
    BASELINE.parent.mkdir(parents=True, exist_ok=True)
    BASELINE.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {BASELINE.relative_to(RUST)}: run `metadata -m` on it")


def _loose(statements: str) -> str:
    """Without casts and brackets: PostgreSQL writes a check on a list of words in another form once it is rebuilt."""
    return re.sub(r"::character varying|::text(\[\])?|[()]", "", statements)


def _check(db: Cluster, statements: str) -> None:
    """The file is what the migrations build now, and builds a schema that dumps the same."""
    text = BASELINE.read_text(encoding="utf-8")
    db.sql("public", f"CREATE SCHEMA {_BUILT_BY_BASELINE};")
    db.sql(_BUILT_BY_BASELINE, "SET check_function_bodies = false;\n" + text)
    if not text.endswith(statements) or _loose(_statements(db, _BUILT_BY_BASELINE)) != _loose(statements):
        sys.exit("baseline.sql doesn't build what the migrations build: run this script without `check`")
    print("baseline.sql builds what the migrations build")


def main() -> None:
    with cluster() as db:
        migrate(db, "from_alembic")
        statements = _statements(db, "from_alembic")
        if sys.argv[1:] == ["check"]:
            _check(db, statements)
        else:
            _write(statements)


if __name__ == "__main__":
    main()
