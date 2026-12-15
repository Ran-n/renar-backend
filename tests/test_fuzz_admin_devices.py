#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:46.270007
Revised: 2026/12/15 18:25:52.546945

Fuzz tests (hypothesis) for the three JSON routes a paired phone calls
without a session: whatever it sends, the answer is a refusal (401) or a
validation error (422), never a 500 and never a session; a well-formed
challenge request gets a challenge, real or decoy.
"""

import pytest
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

pytestmark = pytest.mark.fuzz

_fuzz_settings = settings(max_examples=50, deadline=None, suppress_health_check=[HealthCheck.function_scoped_fixture])

_text = st.text(alphabet=st.characters(blacklist_categories=("Cs",), max_codepoint=0xFFFF), max_size=600)
_value = st.one_of(st.none(), st.booleans(), st.integers(), st.floats(allow_nan=False, allow_infinity=False), _text)
_body = st.one_of(
    st.dictionaries(
        st.sampled_from(["code", "name", "public_key", "device_id", "challenge", "signature"]), _value, max_size=6
    ),
    st.lists(_value, max_size=3),
    _value,
)


@_fuzz_settings
@given(route=st.sampled_from(["pair", "challenge", "session"]), body=_body)
def test_phone_routes_never_500_or_let_in(client, admin_enabled, route, body):
    client.cookies.clear()
    r = client.post(f"/admin/devices/{route}", json=body)
    if route == "challenge" and r.status_code == 200:
        # any valid id gets a challenge (a decoy for a made-up one), so the route can't tell them apart
        assert list(r.json()) == ["challenge"]
    else:
        assert r.status_code in (401, 422), f"{r.status_code} on {route} {body!r}:\n{r.text}"
    assert "set-cookie" not in r.headers
