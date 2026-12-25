#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:56.556369
Revised: 2026/12/25 14:48:09.580278

Records today's answers, which the Rust server must repeat: ``uv run python rust/scripts/contract.py [group …]``.

Writes contract/seed.sql (made-up accounts, their hashes and secrets made by the Python code) and one JSON file per
group of contract_cases.py, each asked of a Python server and a database of its own. The Rust server's integration
tests ask it the same and compare. Without names, the seed and every group are made again.
"""

import json
import re
import socket
import sys
import tempfile
import time
from datetime import UTC, datetime, timedelta
from pathlib import Path

import blake3
import contract_seed
import pyotp
from contract_cases import GROUPS
from throwaway import RUST, Cluster, cluster, kept_header, migrate, python_env, python_server

CONTRACT = RUST / "contract"
SEED = CONTRACT / "seed.sql"
_TOKEN = re.compile(r'("(?:access_token|challenge)":)"ey[\w.-]+"')
_TIME = re.compile(r'"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)"')
_VERSION = re.compile(r'("version":)"[^"]+"')
_RECENT = timedelta(days=60)


def _recent(match: re.Match[str]) -> str:
    age = datetime.now(UTC) - datetime.fromisoformat(match[1])
    return '"<recent>"' if abs(age) < _RECENT else match[0]


def _steady(text: str) -> str:
    """An answer without what differs from one run to the next: tokens, and times near now,
    and the server's version."""
    return _VERSION.sub(r'\1"<version>"', _TIME.sub(_recent, _TOKEN.sub(r'\1"<token>"', text)))


def _is_text(headers: list[list[str]]) -> bool:
    return not any(name == "content-type" and value.startswith("image/") for name, value in headers)


def _wait_for_a_new_code() -> None:
    """The steps after this one use the same authenticator code: start them early in its 30 seconds."""
    while time.time() % 30 > 8:
        time.sleep(0.5)


class Conversation:
    """One group's steps, asked of a server and its database."""

    def __init__(self, port: int, db: Cluster, schema: str) -> None:
        self.port, self.db, self.schema = port, db, schema
        self.kept: dict[str, str] = {}

    def _fill(self, text: str) -> str:
        text = text.replace("{code}", pyotp.TOTP(contract_seed.AUTHENTICATOR).now())
        for name, value in self.kept.items():
            text = text.replace(f"{{{name}}}", value)
        return text

    def _request(self, step: dict) -> bytes:
        headers = {"Host": "renar.test", "Connection": "close", **step["headers"]}
        body = b"" if step["body"] is None else self._fill(step["body"]).encode(step.get("encoding", "utf-8"))
        if body or step["body"] is not None:
            headers["Content-Length"] = str(len(body))
        lines = [f"{step['method']} {step['path']} HTTP/1.1"]
        lines += [f"{name}: {self._fill(value)}" for name, value in headers.items()]
        return "\r\n".join([*lines, "", ""]).encode() + body

    def _send(self, step: dict) -> bytes:
        with socket.create_connection(("127.0.0.1", self.port), timeout=60) as connection:
            connection.sendall(self._request(step))
            return b"".join(iter(lambda: connection.recv(65536), b""))

    def _ask(self, step: dict) -> dict:
        head, _, body = self._send(step).partition(b"\r\n\r\n")
        first, *lines = head.decode("latin-1").split("\r\n")
        headers = sorted(tuple(line.split(": ", 1)) for line in lines)
        headers = [[name.lower(), value] for name, value in headers if name.lower() not in {"date", "connection"}]
        for name, field in step.get("keep", {}).items():
            self.kept[name] = json.loads(body)[field]
        text = _steady(body.decode("utf-8")) if _is_text(headers) else f"blake3:{blake3.blake3(body).hexdigest()}"
        if "<" in text:  # what stands in for a token or a time has another length
            headers = [pair for pair in headers if pair[0] != "content-length"]
        return {**step, "answer": {"status": int(first.split()[1]), "headers": headers, "body": text}}

    def take(self, step: dict) -> dict:
        """The step with what came of it."""
        if "sql" in step:
            self.db.sql(self.schema, step["sql"])
            return step
        if "query" in step:
            return {**step, "answer": self.db.sql(self.schema, step["query"]).splitlines()}
        if "wait" in step:
            time.sleep(step["wait"])
            return step
        if "new_code" in step:
            _wait_for_a_new_code()
            return step
        return self._ask(step)


def _record(db: Cluster, name: str) -> None:
    first_sql, steps = GROUPS[name]
    migrate(db, name)
    db.sql(name, SEED.read_text(encoding="utf-8") + first_sql)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        folder = Path(temporary)
        (folder / "admin.key").write_bytes(contract_seed.SEALING_KEY)
        with python_server(python_env(db.url(name), folder), folder) as port:
            conversation = Conversation(port, db, name)
            taken = [conversation.take(step) for step in steps]
    text = json.dumps({"sql": first_sql, "steps": taken}, ensure_ascii=False, indent=1)
    (CONTRACT / f"{name}.json").write_text(text + "\n", encoding="utf-8", newline="\n")
    print(f"recorded {name}: {len(taken)} steps", flush=True)


def main() -> None:
    CONTRACT.mkdir(exist_ok=True)
    if not sys.argv[1:]:
        SEED.write_text(kept_header(SEED) + contract_seed.statements(), encoding="utf-8", newline="\n")
    with cluster() as db:
        for name in sys.argv[1:] or GROUPS:
            _record(db, name)


if __name__ == "__main__":
    main()
