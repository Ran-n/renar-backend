#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:22.120968
Revised: 2026/12/25 13:56:22.120968

The live test server has the `/_itest/...` routes but none of the contract recorder's (tests/contract/hooks.py), which
empty the whole database: they answer 404 over real HTTP too.
"""

import pytest
from test_contract_routes import address, hooks

pytestmark = pytest.mark.integration


@pytest.mark.parametrize(("method", "path"), hooks.ROUTES)
def test_the_live_test_server_answers_404(http_client, method, path):
    assert http_client.request(method, address(path), json={}).status_code == 404
