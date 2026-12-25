#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:56.835389
Revised: 2026/12/25 14:42:39.729158

Runs both servers on one database and uses each one's sign-ins on the other.

    uv run python rust/scripts/cross_check.py

The database is made by today's alembic migrations, so this also shows that the Rust server knows it and leaves it
alone. Build the Rust server first (``cargo build`` in rust/).
"""

import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path

import contract_seed
import pyotp
from contract_cases import PASSWORD
from throwaway import RUST, Cluster, cluster, free_port, migrate, python_env, python_server, wait_until_up

_PROGRAM = RUST / "target/debug" / ("renar-server.exe" if os.name == "nt" else "renar-server")
_SCHEMA = "both"
_OBJECTS = """
SELECT 'relation ' || oid || ' ' || relname || ' ' || relkind::text FROM pg_class
    WHERE relnamespace = current_schema()::regnamespace
UNION ALL SELECT 'function ' || oid || ' ' || proname || ' ' || md5(prosrc) FROM pg_proc
    WHERE pronamespace = current_schema()::regnamespace
UNION ALL SELECT 'version ' || version_num FROM alembic_version ORDER BY 1;
"""


class Server:
    """One of the two, asked over HTTP."""

    def __init__(self, name: str, port: int) -> None:
        self.name, self.port = name, port

    def ask(self, path: str, body: bytes | None = None, **headers: str) -> tuple[int, str]:
        named = {name.replace("_", "-"): value for name, value in headers.items()}
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", data=body, headers=named)
        try:
            with urllib.request.urlopen(request, timeout=30) as answer:
                return answer.status, answer.read().decode()
        except urllib.error.HTTPError as refused:
            return refused.code, refused.read().decode()

    def sign_in(self, name: str) -> dict:
        form = urllib.parse.urlencode({"username": name, "password": PASSWORD}).encode()
        return json.loads(self.ask("/auth/login", form)[1])

    def me(self, token: str) -> tuple[int, str]:
        return self.ask("/auth/me", Authorization=f"Bearer {token}")

    def finish(self, challenge: str) -> tuple[int, str]:
        code = pyotp.TOTP(contract_seed.AUTHENTICATOR).now()
        body = json.dumps({"challenge": challenge, "code": code}).encode()
        return self.ask("/auth/login/code", body, Content_Type="application/json")


def _require(what: str, *, holds: bool) -> None:
    print(("ok      " if holds else "FAILED  ") + what, flush=True)
    if not holds:
        sys.exit(1)


def _tokens(maker: Server, reader: Server) -> None:
    for name in ("seed_plain", "seed_full", "seed_long"):
        token = maker.sign_in(name)["access_token"]
        own, other = maker.me(token), reader.me(token)
        _require(
            f"{name}'s token by {maker.name} works on {reader.name}, same answer", holds=own == other and own[0] == 200
        )


def _challenges(maker: Server, reader: Server, sql: Callable[[str], str]) -> None:
    sql("UPDATE user_authenticators SET last_step = NULL;")
    challenge = maker.sign_in("seed_code")["challenge"]
    status, body = reader.finish(challenge)
    _require(f"a challenge by {maker.name} is finished on {reader.name}", holds=status == 200)
    _require(f"and its token works on {maker.name}", holds=maker.me(json.loads(body)["access_token"])[0] == 200)
    again = maker.finish(maker.sign_in("seed_code")["challenge"])[0]
    _require(f"the code used on {reader.name} is used up on {maker.name}", holds=again == 401)


def _password_change(python: Server, rust: Server, sql: Callable[[str], str]) -> None:
    tokens = [server.sign_in("seed_plain")["access_token"] for server in (python, rust)]
    time.sleep(0.01)
    sql("UPDATE users SET password_changed_at = clock_timestamp() WHERE username = 'seed_plain';")
    ended = [server.me(token)[0] for server in (python, rust) for token in tokens]
    _require("a password change ends both servers' tokens on both", holds=ended == [401] * 4)


def _check(db: Cluster, folder: Path) -> None:
    def sql(script: str) -> str:
        return db.sql(_SCHEMA, script)

    env, port, before = python_env(db.url(_SCHEMA), folder), free_port(), sql(_OBJECTS)
    log = folder / "rust.log"
    with python_server(env, folder) as python_port, log.open("w", encoding="utf-8") as output:
        command = [str(_PROGRAM), "--host", "127.0.0.1", "--port", str(port)]
        started = subprocess.Popen(command, cwd=folder, env=env, stdout=output, stderr=subprocess.STDOUT)
        try:
            wait_until_up(started, port, log)
            _require("the Rust server leaves alembic's database as it was", holds=sql(_OBJECTS) == before)
            python, rust = Server("Python", python_port), Server("Rust", port)
            for maker, reader in ((python, rust), (rust, python)):
                _tokens(maker, reader)
                _challenges(maker, reader, sql)
            _password_change(python, rust, sql)
        finally:
            started.terminate()
            started.wait()


def main() -> None:
    with cluster() as db, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        migrate(db, _SCHEMA)
        db.sql(_SCHEMA, contract_seed.statements())
        folder = Path(temporary)
        (folder / "admin.key").write_bytes(contract_seed.SEALING_KEY)
        _check(db, folder)


if __name__ == "__main__":
    main()
