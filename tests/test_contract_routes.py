#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:22.071759
Revised: 2026/12/25 13:56:22.071759

The contract recorder's test-only routes (tests/contract/hooks.py) empty the database and hand out e-mail codes, so no
server but its own may have them: an ordinary one answers 404, the shipped source does not know them, and `register`
refuses a database that is not a contract run's own.
"""

import importlib.util
from pathlib import Path

import pytest
from fastapi import FastAPI

from renar_backend.main import app

ROOT = Path(__file__).resolve().parent.parent


def _load_hooks():
    spec = importlib.util.spec_from_file_location("contract_hooks", ROOT / "tests" / "contract" / "hooks.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


hooks = _load_hooks()


def address(path: str) -> str:
    """A real address for one of `hooks.ROUTES`."""
    return path.replace("{username}", "alice")


@pytest.mark.parametrize(("method", "path"), hooks.ROUTES)
def test_an_ordinary_server_answers_404(client, alice, method, path):
    answer = client.request(method, address(path), json={})
    assert (answer.status_code, answer.json()) == (404, {"detail": "Not Found"})
    assert client.get("/auth/me", headers=alice[1]).status_code == 200  # nothing was emptied


def test_no_route_of_the_app_is_under_the_prefix():
    assert not [route.path for route in app.routes if getattr(route, "path", "").startswith(hooks.PREFIX)]


def test_the_shipped_source_does_not_know_them():
    source = (ROOT / "src").rglob("*.py")
    assert not [path.name for path in source if hooks.PREFIX in path.read_text(encoding="utf-8")]


@pytest.mark.parametrize("target", [app, FastAPI()], ids=["the app", "a new app"])
def test_register_refuses_any_database_but_a_contract_runs_own(target):
    before = list(target.routes)
    with pytest.raises(hooks.NotAThrowawayServer, match="renar_test_"):
        hooks.register(target)
    assert target.routes == before
