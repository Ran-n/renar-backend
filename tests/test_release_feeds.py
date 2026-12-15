#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:49:54.255211
Revised: 2026/12/15 15:46:50.169389

release_feeds.py: the latest release as GitHub and GitLab report it. Both shapes read
the same, one forge down lets the other decide (with a WARNING naming it), both down is
a retryable failure naming each reason, forges disagreeing on the newest tag offer
nothing, and the settings refuse an empty feed list at start-up.
"""

import logging

import httpx
import pytest
from pydantic import ValidationError

from renar_backend import release_feeds
from renar_backend.config import Settings

GITHUB = "https://api.github.com/repos/o/r/releases/latest"
GITLAB = "https://gitlab.com/api/v4/projects/o%2Fr/releases/permalink/latest"


def _github(tag):
    return {
        "tag_name": tag,
        "html_url": f"https://github.com/o/r/releases/{tag}",
        "body": "notes",
        "assets": [{"name": "a.tar.gz", "browser_download_url": "https://github.com/dl/a.tar.gz"}, {"name": "x"}],
    }


def _gitlab(tag):
    return {
        "tag_name": tag,
        "description": "gl notes",
        "_links": {"self": f"https://gitlab.com/o/r/-/releases/{tag}"},
        "assets": {
            "links": [
                {"name": "a.tar.gz", "url": "https://gitlab.com/u/a", "direct_asset_url": "https://gitlab.com/d/a"},
                {"name": "b.b3", "url": "https://gitlab.com/u/b"},
                {"url": "nameless"},
            ]
        },
    }


def _client(answers):
    def handler(request):
        answer = answers[str(request.url)]
        if isinstance(answer, Exception):
            raise answer
        if isinstance(answer, int):
            return httpx.Response(answer, text="no")
        return httpx.Response(200, json=answer)

    return httpx.Client(transport=httpx.MockTransport(handler))


def test_github_and_gitlab_agreeing_give_the_first_feeds_release():
    release = release_feeds.latest(_client({GITHUB: _github("v1.2.0"), GITLAB: _gitlab("v1.2.0")}), [GITHUB, GITLAB])
    assert release.tag == "v1.2.0"
    assert release.forge == "api.github.com"
    assert release.page_url == "https://github.com/o/r/releases/v1.2.0"
    assert release.assets == {"a.tar.gz": "https://github.com/dl/a.tar.gz"}


def test_gitlabs_shape_is_read():
    release = release_feeds.latest(_client({GITLAB: _gitlab("v1.2.0")}), [GITLAB])
    assert release.notes == "gl notes"
    assert release.page_url == "https://gitlab.com/o/r/-/releases/v1.2.0"
    assert release.assets == {"a.tar.gz": "https://gitlab.com/d/a", "b.b3": "https://gitlab.com/u/b"}


@pytest.mark.parametrize("links", [["x"], "page", None])
def test_gitlab_links_that_are_not_an_object_give_no_page(links):
    """Regression: a list or text there raised AttributeError past the feed's error handling."""
    release = release_feeds.latest(_client({GITLAB: {**_gitlab("v1.2.0"), "_links": links}}), [GITLAB])
    assert (release.tag, release.page_url) == ("v1.2.0", "")


@pytest.mark.parametrize(
    "assets",
    [7, "text", [{"name": 5, "browser_download_url": "https://x"}], [{"name": "a", "browser_download_url": 3}]],
)
def test_github_assets_of_the_wrong_type_are_left_out(assets):
    release = release_feeds.latest(_client({GITHUB: {**_github("v1.2.0"), "assets": assets}}), [GITHUB])
    assert (release.tag, release.assets) == ("v1.2.0", {})


@pytest.mark.parametrize("links", [7, {"a": 1}, [{"name": ["a"], "url": "https://x"}], [{"name": "a", "url": 9}]])
def test_gitlab_asset_links_of_the_wrong_type_are_left_out(links):
    release = release_feeds.latest(_client({GITLAB: {**_gitlab("v1.2.0"), "assets": {"links": links}}}), [GITLAB])
    assert (release.tag, release.assets) == ("v1.2.0", {})


@pytest.mark.parametrize("failure", [404, httpx.ConnectError("down"), "not json"])
def test_one_forge_down_lets_the_other_decide(failure, caplog):
    down = failure if failure != "not json" else {"message": "no tag"}
    with caplog.at_level(logging.WARNING):
        release = release_feeds.latest(_client({GITHUB: _github("v1.2.0"), GITLAB: down}), [GITHUB, GITLAB])
    assert release.tag == "v1.2.0"
    assert "release feed gitlab.com is unusable" in caplog.text


def test_both_down_is_a_retryable_failure_naming_each():
    with pytest.raises(release_feeds.FeedError) as failed:
        release_feeds.latest(_client({GITHUB: 503, GITLAB: httpx.ConnectError("no route")}), [GITHUB, GITLAB])
    assert failed.value.retryable
    assert "api.github.com:" in str(failed.value) and "gitlab.com: no route" in str(failed.value)


def test_forges_disagreeing_offer_nothing(caplog):
    with caplog.at_level(logging.WARNING), pytest.raises(release_feeds.FeedError) as failed:
        release_feeds.latest(_client({GITHUB: _github("v1.3.0"), GITLAB: _gitlab("v1.2.0")}), [GITHUB, GITLAB])
    assert "The forges disagree about the latest release" in str(failed.value)
    assert "api.github.com says v1.3.0, gitlab.com says v1.2.0" in str(failed.value)
    assert failed.value.retryable
    assert "disagree" in caplog.text


def test_an_empty_feed_list_is_refused_at_start_up(monkeypatch):
    monkeypatch.setenv("UPDATE_FEEDS", "[]")
    with pytest.raises(ValidationError, match="UPDATE_FEEDS is empty"):
        Settings()


def test_the_default_feeds_are_github_then_gitlab():
    feeds = Settings.model_fields["update_feeds"].default
    assert [release_feeds.forge_of(url) for url in feeds] == ["api.github.com", "gitlab.com"]


@pytest.mark.parametrize("address", ["javascript:alert(1)", "http://github.com/dl/a.tar.gz", "https:///no-host", ""])
def test_an_address_that_is_not_https_is_dropped(address):
    github = {**_github("v1.2.0"), "html_url": address}
    github["assets"] = [*github["assets"], {"name": "b.b3", "browser_download_url": address}]
    gitlab = {**_gitlab("v1.2.0"), "_links": {"self": address}}
    gitlab["assets"] = {"links": [{"name": "c.minisig", "url": address}]}
    for feed, body in ((GITHUB, github), (GITLAB, gitlab)):
        release = release_feeds.latest(_client({feed: body}), [feed])
        assert release.page_url == ""
        assert "b.b3" not in release.assets and "c.minisig" not in release.assets
