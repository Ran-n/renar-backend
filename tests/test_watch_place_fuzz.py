#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:49:18.568923
Revised: 2026/12/20 17:56:54.892868

Item 66, fuzz: arbitrary JSON on the two place routes never answers 500.
"""

import pytest
from hypothesis import given
from hypothesis import strategies as st
from test_fuzz import _fuzz_settings, _fuzzy_text

pytestmark = pytest.mark.regression

_values = st.one_of(
    st.none(),
    st.booleans(),
    st.integers(min_value=-(2**40), max_value=2**40),
    st.floats(allow_nan=False, allow_infinity=False),
    _fuzzy_text,
    st.sampled_from(["tv", "computer", "tablet", "phone", "cinema", "moon", ""]),
)
_bodies = st.dictionaries(
    st.sampled_from(["screen", "place", "provider_id", "season", "episode", "junk"]), _values, max_size=5
)


@_fuzz_settings
@given(body=_bodies)
def test_the_watch_place_routes_never_500(client, alice, body):
    _, headers = alice
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Fuzz Place", "total_episodes": 2}, headers=headers
    ).json()
    if "id" not in show:  # a duplicate title from an earlier example
        show = client.get("/media", headers=headers).json()[0]
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    r = client.put(f"/media/{show['id']}/watch-place", json=body, headers=headers)
    assert r.status_code < 500, f"500 on body={body!r}:\n{r.text}"
    events = client.get(f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers)
    if events.status_code == 200 and events.json():
        r = client.put(f"/media/{show['id']}/rewatch-events/{events.json()[0]['id']}/place", json=body, headers=headers)
        assert r.status_code < 500, f"500 on event body={body!r}:\n{r.text}"
