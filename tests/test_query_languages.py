#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:28:20.188120
Revised: 2026/12/14 04:28:20.188120

Language query parameters: GET /media?lang= and GET /diary?lang= take only the
app's languages (schemas/media.py APP_LANGUAGE). Any other string is refused
with 422 before it can drive a TMDB translation fetch or be cached.
"""

import pytest

pytestmark = pytest.mark.regression

APP_LANGUAGES = ["en", "gl", "pt", "es", "eo"]
NOT_APP_LANGUAGES = ["fr", "pt-BR", "EN", "", " es", "es ", "english", "x" * 11, "es;drop", "../es"]


@pytest.mark.parametrize("lang", APP_LANGUAGES)
def test_media_accepts_each_app_language(client, alice, lang):
    _, headers = alice
    assert client.get("/media", params={"lang": lang}, headers=headers).status_code == 200


@pytest.mark.parametrize("lang", NOT_APP_LANGUAGES)
def test_media_refuses_a_language_outside_the_app(client, alice, lang):
    _, headers = alice
    r = client.get("/media", params={"lang": lang}, headers=headers)
    assert r.status_code == 422, r.text


@pytest.mark.parametrize("lang", APP_LANGUAGES)
def test_diary_accepts_each_app_language(client, alice, lang):
    _, headers = alice
    assert client.get("/diary", params={"lang": lang}, headers=headers).status_code == 200


@pytest.mark.parametrize("lang", NOT_APP_LANGUAGES)
def test_diary_refuses_a_language_outside_the_app(client, alice, lang):
    _, headers = alice
    r = client.get("/diary", params={"lang": lang}, headers=headers)
    assert r.status_code == 422, r.text
