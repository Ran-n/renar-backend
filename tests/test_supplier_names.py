#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.392864
Revised: 2026/12/10 20:38:09.392864

The API names no supplier (item 85), and no user-facing error detail names
one either (item 87). The OpenAPI walk covers every path, parameter, schema
name and schema property the public API publishes. The detail walk reads the
source tree, so a detail built by a helper, a constant or an f-string is
checked the same as a literal.
"""

import ast
import re
from pathlib import Path

import pytest

from renar_backend.main import app

SUPPLIER = re.compile(r"tmdb|openlibrary|open library|tvdb|wikidata|imdb|thetvdb", re.IGNORECASE)
SRC = Path(__file__).resolve().parent.parent / "src" / "renar_backend"
# Text the owner keeps naming the sources in: attribution and the privacy policy (item 87).
ATTRIBUTION_FILES = {"legal_notice_texts.py", "legal_notices.py", "about.py"}
# Owner-only admin pages may keep supplier names (item 85, out of scope).
ADMIN_DIR = SRC / "routers" / "admin"


def _walk(node, found: list[str], where: str) -> None:
    """Every string in a schema, a path, a parameter or a property name."""
    if isinstance(node, dict):
        for key, value in node.items():
            if SUPPLIER.search(str(key)):
                found.append(f"{where}: key {key!r}")
            _walk(value, found, where)
    elif isinstance(node, list):
        for item in node:
            _walk(item, found, where)
    elif isinstance(node, str) and SUPPLIER.search(node) and node.startswith("/"):
        found.append(f"{where}: {node!r}")


def _operation_findings(path: str, method: str, operation: dict) -> list[str]:
    """Supplier names in one operation's parameters, body and responses."""
    where = f"{method.upper()} {path}"
    found = [f"{where}: parameter {p['name']}" for p in operation.get("parameters", []) if SUPPLIER.search(p["name"])]
    _walk(operation.get("requestBody", {}), found, f"{where} body")
    _walk(operation.get("responses", {}), found, f"{where} response")
    return found


def _schema_findings(schema: dict) -> list[str]:
    """Supplier names in the component schemas: their names and their fields."""
    found: list[str] = []
    for name, definition in schema.get("components", {}).get("schemas", {}).items():
        if SUPPLIER.search(name):
            found.append(f"schema {name}")
        found += [
            f"schema {name}: field {field}" for field in definition.get("properties", {}) if SUPPLIER.search(field)
        ]
    return found


def test_no_public_path_or_schema_names_a_supplier():
    schema = app.openapi()
    found = [f"path {path}" for path in schema["paths"] if SUPPLIER.search(path)]
    for path, operations in schema["paths"].items():
        for method, operation in operations.items():
            found += _operation_findings(path, method, operation)
    found += _schema_findings(schema)
    assert not found, "\n".join(found)


def _source_files():
    for path in sorted(SRC.rglob("*.py")):
        if path.name in ATTRIBUTION_FILES or ADMIN_DIR in path.parents:
            continue
        yield path


def _strings_of(node) -> list[str]:
    """Every string literal inside ``node`` (f-string parts included)."""
    return [child.value for child in ast.walk(node) if isinstance(child, ast.Constant) and isinstance(child.value, str)]


def _named_texts(node, constants: dict[str, str]) -> list[str]:
    """Strings in ``node``, plus the text of any name in it that is a module
    string constant (a detail often comes from one, e.g. a constants.py text)."""
    texts = _strings_of(node)
    texts += [constants[child.id] for child in ast.walk(node) if isinstance(child, ast.Name) and child.id in constants]
    return texts


def _detail_texts(tree: ast.AST, constants: dict[str, str]) -> list[tuple[int, str]]:
    """(line, text) for every string that reaches an error detail: the
    ``detail=`` keyword of any call, and the positional arguments of a call to
    HTTPException or to a helper named like an error (``*_unprocessable``)."""
    found: list[tuple[int, str]] = []
    for call in ast.walk(tree):
        if not isinstance(call, ast.Call):
            continue
        name = getattr(call.func, "id", None) or getattr(call.func, "attr", "") or ""
        for keyword in call.keywords:
            if keyword.arg == "detail":
                found.extend((keyword.value.lineno, text) for text in _named_texts(keyword.value, constants))
        if name == "HTTPException" or name.endswith("unprocessable"):
            for arg in call.args:
                found.extend((arg.lineno, text) for text in _named_texts(arg, constants))
    return found


def _string_constants(tree: ast.AST) -> dict[str, str]:
    """Module-level ``NAME = "text"`` assignments of one file."""
    return {
        target.id: node.value.value
        for node in (tree.body if isinstance(tree, ast.Module) else [])
        if isinstance(node, ast.Assign) and isinstance(node.value, ast.Constant) and isinstance(node.value.value, str)
        for target in node.targets
        if isinstance(target, ast.Name)
    }


_SHARED_CONSTANTS = _string_constants(ast.parse((SRC / "constants.py").read_text(encoding="utf-8")))


@pytest.mark.parametrize("path", list(_source_files()), ids=lambda p: p.relative_to(SRC).as_posix())
def test_no_error_detail_names_a_supplier(path: Path):
    tree = ast.parse(path.read_text(encoding="utf-8"))
    constants = _SHARED_CONSTANTS | _string_constants(tree)
    offenders = [
        f"{path.name}:{line}: {text!r}" for line, text in _detail_texts(tree, constants) if SUPPLIER.search(text)
    ]
    assert not offenders, "\n".join(offenders)
