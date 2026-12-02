#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.977474
Revised: 2026/12/01 11:22:08.536017

Fuzz (hypothesis) for the watch clock and date routes (items 59 and 60): any
X-UTC-Offset header still records the watch, and any body or id on
PATCH /media/{id}/watch-date and PATCH /media/{id}/rewatch-events/{event_id}/date
answers 200, 404 or 422, never a 500.
"""

import pytest
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

pytestmark = pytest.mark.fuzz

_fuzz_settings = settings(max_examples=40, deadline=None, suppress_health_check=[HealthCheck.function_scoped_fixture])
_ANSWERS = (200, 404, 422)
_printable = st.characters(min_codepoint=0x20, max_codepoint=0x7E)
_header_values = st.text(alphabet=_printable, max_size=30) | st.integers(-(10**12), 10**12).map(str)
_dates = st.one_of(
    st.none(),
    st.text(max_size=40),
    st.datetimes().map(lambda d: d.isoformat()),
    st.datetimes(timezones=st.timezones()).map(lambda d: d.isoformat()),
    st.integers(),
)
_numbers = st.one_of(st.none(), st.integers(min_value=-(10**12), max_value=10**12), st.text(max_size=5))
_bodies = st.fixed_dictionaries(
    {},
    optional={
        "season": _numbers,
        "episode": _numbers,
        "watched_at": _dates,
        "utc_offset_minutes": _numbers,
    },
)


def _show(client, headers) -> int:
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Fuzz Dates", "total_episodes": 2}, headers=headers
    ).json()
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    return show["id"]


@_fuzz_settings
@given(value=_header_values)
def test_any_utc_offset_header_still_records_the_watch(client, alice, value):
    _, headers = alice
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Fuzz Clock", "total_episodes": 1}, headers=headers
    ).json()
    r = client.put(
        f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers={**headers, "X-UTC-Offset": value}
    )
    assert r.status_code == 200, f"{r.status_code} for X-UTC-Offset={value!r}:\n{r.text}"
    client.delete(f"/media/{show['id']}", headers=headers)


@_fuzz_settings
@given(body=_bodies)
def test_watch_date_never_500s_on_any_body(client, alice, body):
    _, headers = alice
    show_id = _show(client, headers)
    r = client.patch(f"/media/{show_id}/watch-date", json=body, headers=headers)
    assert r.status_code in _ANSWERS, f"{r.status_code} for {body!r}:\n{r.text}"
    client.delete(f"/media/{show_id}", headers=headers)


@_fuzz_settings
@given(event_id=st.integers(min_value=-(10**12), max_value=10**12), body=_bodies)
def test_rewatch_event_date_never_500s_on_any_id_or_body(client, alice, event_id, body):
    _, headers = alice
    show_id = _show(client, headers)
    r = client.patch(f"/media/{show_id}/rewatch-events/{event_id}/date", json=body, headers=headers)
    assert r.status_code in _ANSWERS, f"{r.status_code} for id={event_id} {body!r}:\n{r.text}"
    client.delete(f"/media/{show_id}", headers=headers)
