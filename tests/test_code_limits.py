#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 15:33:59.251324
Revised: 2026/12/07 15:39:20.478858

The clean-code limits ruff can't measure (tests/_code_limits.py): the whole
tree stays within them, and the checker counts what it should: injected
arguments left out, reasons honoured, stale reasons reported.
"""

import textwrap
from pathlib import Path

import pytest
from _code_limits import check_file, check_tree

ROOT = Path(__file__).resolve().parent.parent


def test_the_tree_is_within_the_limits():
    findings = check_tree(ROOT)
    assert not findings, "\n".join(map(str, findings))


def _check(tmp_path: Path, source: str, *, where: str = "src/m.py") -> list[str]:
    path = tmp_path / where
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(source), encoding="utf-8")
    return [finding.problem for finding in check_file(path, tmp_path)]


def test_a_fourth_positional_parameter_is_reported(tmp_path):
    assert _check(tmp_path, "def f(a, b, c, d): pass\n") == ["4 positional parameters (max 3)"]
    assert _check(tmp_path, "def f(a, b, c, *, d): pass\n") == []


def test_a_fifth_parameter_is_reported_even_keyword_only(tmp_path):
    assert _check(tmp_path, "def f(a, b, *, c, d, e): pass\n") == ["5 parameters (max 4)"]


def test_self_and_cls_are_not_counted(tmp_path):
    assert _check(tmp_path, "class C:\n    def f(self, a, b, c): pass\n") == []


@pytest.mark.parametrize("marker", ["Depends", "Form", "Query", "Security"])
def test_fastapi_markers_are_injected(tmp_path, marker):
    source = f"def f(a, b, c, d=Depends(x), e={marker}('')): pass\n"
    assert _check(tmp_path, source) == []


def test_every_argument_of_a_route_is_injected(tmp_path):
    assert _check(tmp_path, "@router.get('/x')\ndef f(a, b, c, d, e): pass\n") == []


def test_tests_and_fixtures_get_their_arguments_injected_but_helpers_do_not(tmp_path):
    source = """
        @pytest.fixture
        def thing(a, b, c, d, e): pass
        def test_x(a, b, c, d, e): pass
        def helper(a, b, c, d, e): pass
    """
    assert _check(tmp_path, source, where="tests/test_x.py") == [
        "5 parameters (max 4); 5 positional parameters (max 3)"
    ]
    assert len(_check(tmp_path, source, where="src/m.py")) == 3  # outside tests nothing is injected


def test_a_long_function_needs_a_reason_and_a_stale_reason_is_reported(tmp_path):
    body = "\n".join(f"    x{i} = {i}" for i in range(41))
    assert _check(tmp_path, f"def f():\n{body}\n") == ["41 code lines (max 40)"]
    assert _check(tmp_path, f"# Size reason: a table\ndef f():\n{body}\n") == []
    assert _check(tmp_path, "# Size reason: none needed\ndef f():\n    pass\n") == [
        "a size reason on a function within the limits"
    ]


def test_docstring_comments_and_blank_lines_are_not_code_lines(tmp_path):
    lines = "\n".join(["    x = 1"] * 40)
    source = f'def f():\n    """Doc.\n\n    More doc."""\n    # a comment\n\n{lines}\n'
    assert _check(tmp_path, source) == []


def test_a_long_file_needs_a_reason_and_a_stale_reason_is_reported(tmp_path):
    long = "\n".join(f"x{i} = {i}" for i in range(501)) + "\n"
    assert _check(tmp_path, long) == ["501 lines (max 500) and no file-size reason"]
    assert _check(tmp_path, "# File-size reason: one table\n" + long) == []
    assert _check(tmp_path, "# File-size reason: none needed\nx = 1\n") == [
        "a file-size reason on a file within the limit"
    ]


@pytest.mark.parametrize("comment", ["# noqa", "# noqa: E402", "# noqa: E402, F401"])
def test_a_noqa_needs_a_reason(tmp_path, comment):
    assert _check(tmp_path, f"import os  {comment}\n") == ["a noqa without its codes and a reason"]


def test_a_noqa_with_a_reason_passes(tmp_path):
    assert _check(tmp_path, "import os  # noqa: E402 after the environment is set\n") == []
