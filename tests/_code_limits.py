#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 15:33:59.278275
Revised: 2026/12/07 16:20:03.019692

The clean-code limits ruff can't measure, checked over ``src/``, ``tests/`` and ``alembic/``
(docs/design-decisions.md, "Clean-code limits in tests" and "Clean-code
limits ruff can't measure"). renar-frontend has the same checker but for its
folders: a change to one goes to the other.

- a function has at most 4 parameters and 3 positional ones, not counting
  what a framework injects: every parameter of a pytest test or fixture and
  of a FastAPI route, and a parameter whose default is a FastAPI dependency
  marker (``Depends``, ``Form``, ``Query``, …);
- a function has at most 40 code lines (no blank lines, comments or
  docstring);
- a file has at most 500 lines;
- a ``# noqa`` names its codes and says why after them.

An exception carries its reason beside it: ``# Size reason: …`` on the line
above the ``def`` (or its first decorator), or ``# File-size reason: …`` on a
line of its own anywhere in the file. A reason on something within the limits is
reported too, so a stale one doesn't linger.
"""

import ast
import re
from dataclasses import dataclass
from pathlib import Path

MAX_PARAMS = 4
MAX_POSITIONAL = 3
MAX_FUNCTION_LINES = 40
MAX_FILE_LINES = 500
FUNCTION_REASON = "# Size reason:"
FILE_REASON = "# File-size reason:"
_ROUTE_METHODS = {"get", "post", "put", "patch", "delete", "head", "options", "api_route", "websocket"}
_BARE_NOQA = re.compile(r"#\s*noqa(?::\s*[A-Z]+[0-9]+(?:\s*,\s*[A-Z]+[0-9]+)*)?\s*$")
_INJECTED_DEFAULTS = {"Depends", "Security", "Form", "Query", "Path", "Body", "Header", "Cookie", "File"}


@dataclass(frozen=True)
class Finding:
    where: str
    problem: str

    def __str__(self) -> str:
        return f"{self.where}: {self.problem}"


def _decorator_name(node: ast.expr) -> str:
    target = node.func if isinstance(node, ast.Call) else node
    if isinstance(target, ast.Attribute):
        return target.attr
    return target.id if isinstance(target, ast.Name) else ""


def _all_injected(fn: ast.FunctionDef | ast.AsyncFunctionDef, in_tests: bool) -> bool:
    """pytest fills every argument of a test or fixture, FastAPI every one of a route."""
    names = {_decorator_name(d) for d in fn.decorator_list}
    if in_tests and (fn.name.startswith("test_") or "fixture" in names):
        return True
    return bool(names & _ROUTE_METHODS)


def _is_injected_default(default: ast.expr | None) -> bool:
    return isinstance(default, ast.Call) and _decorator_name(default) in _INJECTED_DEFAULTS


def _counted_params(fn: ast.FunctionDef | ast.AsyncFunctionDef) -> tuple[int, int]:
    """(all, positional) parameters, without self/cls and injected ones."""
    args = fn.args
    positional = [*args.posonlyargs, *args.args]
    if positional and positional[0].arg in {"self", "cls"}:
        positional = positional[1:]
    defaults = [None] * (len([*args.posonlyargs, *args.args]) - len(args.defaults)) + list(args.defaults)
    defaults = defaults[-len(positional) :] if positional else []
    kept_positional = [a for a, d in zip(positional, defaults, strict=True) if not _is_injected_default(d)]
    kept_keyword = [a for a, d in zip(args.kwonlyargs, args.kw_defaults, strict=True) if not _is_injected_default(d)]
    return len(kept_positional) + len(kept_keyword), len(kept_positional)


def _code_lines(fn: ast.FunctionDef | ast.AsyncFunctionDef, lines: list[str]) -> int:
    body = fn.body
    if body and isinstance(body[0], ast.Expr) and isinstance(getattr(body[0], "value", None), ast.Constant):
        body = body[1:]  # the docstring
    if not body:
        return 0
    span = lines[body[0].lineno - 1 : fn.end_lineno]
    return sum(1 for line in span if line.strip() and not line.strip().startswith("#"))


def _has_reason(fn: ast.FunctionDef | ast.AsyncFunctionDef, lines: list[str]) -> bool:
    first = min([fn.lineno, *(d.lineno for d in fn.decorator_list)])
    return first >= 2 and lines[first - 2].strip().startswith(FUNCTION_REASON)


def _function_findings(fn, lines: list[str], where: str, *, in_tests: bool) -> list[Finding]:
    problems = []
    if not _all_injected(fn, in_tests):
        total, positional = _counted_params(fn)
        if total > MAX_PARAMS:
            problems.append(f"{total} parameters (max {MAX_PARAMS})")
        if positional > MAX_POSITIONAL:
            problems.append(f"{positional} positional parameters (max {MAX_POSITIONAL})")
    length = _code_lines(fn, lines)
    if length > MAX_FUNCTION_LINES:
        problems.append(f"{length} code lines (max {MAX_FUNCTION_LINES})")
    reasoned = _has_reason(fn, lines)
    if problems and not reasoned:
        return [Finding(f"{where}:{fn.lineno} {fn.name}", "; ".join(problems))]
    if reasoned and not problems:
        return [Finding(f"{where}:{fn.lineno} {fn.name}", "a size reason on a function within the limits")]
    return []


def _file_findings(lines: list[str], where: str) -> list[Finding]:
    reasoned = any(line.startswith(FILE_REASON) for line in lines)
    if len(lines) > MAX_FILE_LINES and not reasoned:
        return [Finding(where, f"{len(lines)} lines (max {MAX_FILE_LINES}) and no file-size reason")]
    if reasoned and len(lines) <= MAX_FILE_LINES:
        return [Finding(where, "a file-size reason on a file within the limit")]
    return []


def _noqa_findings(lines: list[str], where: str) -> list[Finding]:
    return [
        Finding(f"{where}:{number}", "a noqa without its codes and a reason")
        for number, line in enumerate(lines, 1)
        if _BARE_NOQA.search(line)
    ]


def check_file(path: Path, root: Path) -> list[Finding]:
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    where = path.relative_to(root).as_posix()
    in_tests = where.startswith("tests/")
    findings = _file_findings(lines, where) + _noqa_findings(lines, where)
    for node in ast.walk(ast.parse(text)):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            findings += _function_findings(node, lines, where, in_tests=in_tests)
    return findings


SCANNED = ("src", "tests", "alembic")


def check_tree(root: Path) -> list[Finding]:
    files = sorted(p for folder in SCANNED for p in (root / folder).rglob("*.py") if "__pycache__" not in p.parts)
    return [finding for path in files for finding in check_file(path, root)]
