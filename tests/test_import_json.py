#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 21:54:47.407950
Revised: 2026/12/13 22:13:34.302810

A Renar export member that is not JSON (users/import_limits.py load_json) is a
damaged file, answered like any other unreadable archive, not a server error.
"""

import pytest

from renar_backend.users.import_limits import UnreadableImportError, load_json


@pytest.mark.parametrize("raw", [b"{not json", b"\xc3\x28"])
def test_a_member_that_is_not_json_is_unreadable(raw):
    with pytest.raises(UnreadableImportError):
        load_json({"profile.json": raw}, "profile.json")


@pytest.mark.parametrize("member", ["profile", "library", "social"])
@pytest.mark.parametrize("value", [["a", "list"], "a string", 7], ids=["list", "string", "number"])
def test_a_member_of_the_wrong_shape_reads_as_empty(client, alice, member, value):
    from test_import_limits import _import

    user, _ = alice
    assert _import(user["id"], **{member: value})["error"] is None
