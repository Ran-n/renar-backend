#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/10 13:53:25.009536
Revised: 2026/12/13 21:46:54.438965

update_check in git mode (a project with .git): a checkout only moves to the latest
release the forges report, by its tag, and only once that tag holds exactly the signed
release tarball's files. Every state the Server Update page can show on a real git repo
pair (bare origin + clone, the initial commit tagged v0.1.0), what prepare() refuses
before anything moves, and how launch() hands the tag's commit to the helper. Tarball
mode, the lock, the markers and the last-result file are in test_update_check.py.
"""

import os
import subprocess
import sys

import pytest
from _update_fixture import (
    FEED_URL,
    GIT,
    FakeForge,
    git,
    make_pair,
    push_update,
    tag_release,
    tarball_from_tag,
    trust_test_key,
    write_be_pid,
)

from renar_backend import self_update, update_check


@pytest.fixture
def pair(tmp_path, monkeypatch):
    origin, clone = make_pair(tmp_path)
    write_be_pid(clone)
    monkeypatch.setattr(update_check, "REPO", clone)
    monkeypatch.setattr(update_check.settings, "update_feeds", [FEED_URL])
    trust_test_key(monkeypatch)
    return tmp_path, origin, clone


def _release(pair, monkeypatch, version, **tarball):
    """The forge reports ``version`` as the latest release, its tarball built from the tag."""
    tmp, origin, _ = pair
    forge = FakeForge(tmp, version, tarball=tarball_from_tag(origin, version, **tarball))
    monkeypatch.setattr(update_check, "_http", forge.client)
    return forge


def _released(pair, monkeypatch, version, *, subjects):
    tmp, origin, _ = pair
    push_update(tmp, origin, version, subjects=subjects)
    sha = tag_release(tmp, origin, version)
    return sha, _release(pair, monkeypatch, version)


def test_up_to_date_at_the_latest_release(pair, monkeypatch):
    tmp, origin, clone = pair
    _release(pair, monkeypatch, "0.1.0")
    st = update_check.check("0.1.0")
    assert st.mode == update_check.MODE_GIT
    assert st.blocked_reason is None
    assert st.behind_count == 0 and st.behind == []
    assert not st.available
    assert st.branch == "master"
    assert st.head_sha == git(clone, "rev-parse", "HEAD")


def test_a_new_release_lists_its_commits(pair, monkeypatch):
    tmp, origin, _ = pair
    sha, _ = _released(pair, monkeypatch, "0.2.0", subjects=["first change", "second change", "bump"])
    st = update_check.check("0.1.0")
    assert st.available
    assert st.behind_count == 3
    assert [c.split(" ", 1)[1] for c in st.behind] == ["bump", "second change", "first change"]
    assert st.latest_version == "0.2.0" and st.release_tag == "v0.2.0"
    assert st.remote_sha == sha


def test_commits_after_the_last_release_are_not_offered(pair, monkeypatch):
    tmp, origin, _ = pair
    push_update(tmp, origin, "0.2.0", subjects=["unreleased work"])
    _release(pair, monkeypatch, "0.1.0")
    st = update_check.check("0.1.0")
    assert st.blocked_reason is None
    assert not st.available


def test_a_checkout_ahead_of_the_release_is_up_to_date(pair, monkeypatch):
    tmp, origin, clone = pair
    (clone / "local.txt").write_text("x\n", encoding="utf-8")
    git(clone, "add", "local.txt")
    git(clone, "commit", "-m", "local only")
    git(clone, "push", "origin", "master")
    _release(pair, monkeypatch, "0.1.0")
    st = update_check.check("0.1.0")
    assert st.blocked_reason is None and not st.available


def test_a_checkout_the_release_does_not_contain_blocks(pair, monkeypatch):
    tmp, origin, clone = pair
    _released(pair, monkeypatch, "0.2.0", subjects=["remote"])
    (clone / "local.txt").write_text("x\n", encoding="utf-8")
    git(clone, "add", "local.txt")
    git(clone, "commit", "-m", "local only")
    st = update_check.check("0.1.0")
    assert st.blocked_reason == "This checkout has commits that release v0.2.0 doesn't; an update would need a merge."
    assert not st.available


def test_a_release_whose_tag_is_not_in_origin_blocks(pair, monkeypatch):
    tmp, origin, _ = pair
    forge = _release(pair, monkeypatch, "0.1.0")
    forge.version = "0.3.0"  # the forge reports a tag origin doesn't have
    st = update_check.check("0.1.0")
    assert st.blocked_reason.startswith("The release tag v0.3.0 can't be read from origin")


def test_the_forges_failing_blocks_with_retry(pair, monkeypatch):
    tmp, origin, _ = pair
    _release(pair, monkeypatch, "0.1.0").feed_status = 503
    st = update_check.check("0.1.0")
    assert st.blocked_reason.startswith("Couldn't check for updates (")
    assert st.retryable


def test_behind_list_capped(pair, monkeypatch):
    tmp, origin, _ = pair
    monkeypatch.setattr(update_check, "MAX_LISTED_COMMITS", 2)
    _released(pair, monkeypatch, "0.2.0", subjects=["a", "b", "c"])
    st = update_check.check("0.1.0")
    assert st.behind_count == 3
    assert len(st.behind) == 2


def test_dirty_tree_blocks_with_paths(pair, monkeypatch):
    tmp, origin, clone = pair
    _released(pair, monkeypatch, "0.2.0", subjects=["x"])
    (clone / "src" / "renar_backend" / "wip.py").write_text("# wip\n", encoding="utf-8")
    (clone / "uv.lock").write_text("edited\n", encoding="utf-8")
    st = update_check.check("0.1.0")
    assert "uncommitted changes" in st.blocked_reason
    assert sorted(st.dirty_paths) == ["src/renar_backend/wip.py", "uv.lock"]
    assert not st.available


def test_ignored_files_do_not_block(pair, monkeypatch):
    tmp, origin, clone = pair
    _release(pair, monkeypatch, "0.1.0")
    (clone / "logs" / "renar-backend.log").write_text("log\n", encoding="utf-8")
    (clone / self_update.WORK_DIR).mkdir()
    assert update_check.check("0.1.0").blocked_reason is None


def test_wrong_branch_blocks(pair):
    _, _, clone = pair
    git(clone, "checkout", "-b", "feature")
    st = update_check.check("0.1.0")
    assert st.blocked_reason == "Checked out on feature; switch to master to update."


def test_fetch_failure_blocks_not_up_to_date(pair, caplog):
    tmp, _, clone = pair
    git(clone, "remote", "set-url", "origin", str(tmp / "gone.git"))
    st = update_check.check("0.1.0")
    assert st.blocked_reason.startswith("Couldn't check for updates:")
    assert st.retryable
    assert not st.available
    assert "git fetch failed" in caplog.text


def test_lock_blocks(pair):
    assert update_check.take_lock()
    assert update_check.check("0.1.0").blocked_reason == "An update is already in progress."


def test_missing_server_pid_blocks(pair):
    _, _, clone = pair
    (clone / "logs" / "be.pid").unlink()
    assert "wasn't started with `uv run be`" in update_check.check("0.1.0").blocked_reason


# ---- prepare: the tag must hold the signed release ----


def test_prepare_accepts_a_tag_that_matches_its_signed_release(pair, monkeypatch, caplog):
    tmp, origin, clone = pair
    _released(pair, monkeypatch, "0.2.0", subjects=["x"])
    head = git(clone, "rev-parse", "HEAD")
    with caplog.at_level("INFO"):
        assert update_check.prepare(update_check.check("0.1.0")) is None
    assert "verify-source: v0.2.0 matches the signed release" in caplog.text
    assert git(clone, "rev-parse", "HEAD") == head  # prepare moves nothing
    assert not list((clone / self_update.WORK_DIR).glob("*.tar.gz"))  # the download is gone


def _prepare_refusal(st):
    with pytest.raises(update_check.UpdateError) as refused:
        update_check.prepare(st)
    return str(refused.value)


def test_prepare_refuses_a_release_holding_a_file_the_tag_lacks(pair, monkeypatch):
    tmp, origin, clone = pair
    push_update(tmp, origin, "0.2.0", subjects=["x"])
    tag_release(tmp, origin, "0.2.0")
    _release(pair, monkeypatch, "0.2.0", extra={"src/renar_backend/backdoor.py": b"x = 1\n"})
    head = git(clone, "rev-parse", "HEAD")
    message = _prepare_refusal(update_check.check("0.1.0"))
    assert message.startswith("Blocked at verify-source:") and "backdoor.py" in message
    assert git(clone, "rev-parse", "HEAD") == head


def test_prepare_refuses_a_tag_holding_code_the_release_lacks(pair, monkeypatch):
    tmp, origin, _ = pair
    push_update(tmp, origin, "0.2.0", subjects=["x"])
    tag_release(tmp, origin, "0.2.0")
    forge = _release(pair, monkeypatch, "0.2.0")
    # the remote moved the tag to a commit with one more module than the signed release
    other = tmp / "tagger-0.2.0"
    (other / "src" / "renar_backend" / "sneaky.py").write_text("y = 2\n", encoding="utf-8")
    git(other, "add", ".")
    git(other, "commit", "-m", "sneaky")
    git(other, "tag", "-f", "v0.2.0")
    git(other, "push", "-f", "origin", "v0.2.0")
    git(update_check.REPO, "fetch", "--tags", "--force", "origin")
    assert forge.version == "0.2.0"
    message = _prepare_refusal(update_check.check("0.1.0"))
    assert "sneaky.py" in message and "not in the release" in message


def test_prepare_refuses_a_release_signed_by_another_key(pair, monkeypatch):
    tmp, origin, _ = pair
    _, forge = _released(pair, monkeypatch, "0.2.0", subjects=["x"])
    forge.signature = "untrusted comment: x\nRWQAAAAAAAAAAAAA\ntrusted comment: x\nAAAA\n"
    assert "isn't signed with this server's key" in _prepare_refusal(update_check.check("0.1.0"))


def test_prepare_refuses_when_nothing_is_newer(pair, monkeypatch):
    tmp, origin, _ = pair
    _release(pair, monkeypatch, "0.1.0")
    with pytest.raises(update_check.UpdateError, match="Nothing newer"):
        update_check.prepare(update_check.check("0.1.0"))


def test_prepare_refuses_a_tree_edited_since_the_check(pair, monkeypatch):
    tmp, origin, clone = pair
    _released(pair, monkeypatch, "0.2.0", subjects=["x"])
    st = update_check.check("0.1.0")
    (clone / "uv.lock").write_text("edited after the check", encoding="utf-8")
    assert "uncommitted changes" in _prepare_refusal(st)


@pytest.mark.parametrize("deps", ["dev", "prod"])
def test_launch_hands_the_release_commit_to_the_helper(pair, monkeypatch, deps):
    tmp, origin, clone = pair
    write_be_pid(clone, port=8123, scheme="https", deps=deps)
    sha, _ = _released(pair, monkeypatch, "0.2.0", subjects=["x"])
    st = update_check.check("0.1.0")
    started = {}
    monkeypatch.setattr(subprocess, "Popen", lambda cmd, **kw: started.update(cmd=cmd, kwargs=kw))
    monkeypatch.setenv("UV", "/opt/uv")
    log_path = update_check.launch(st, None)
    cmd = started["cmd"]
    assert cmd[:3] == [getattr(sys, "_base_executable", sys.executable), "-I", self_update.__file__]
    args = dict(zip(cmd[3::2], cmd[4::2], strict=False))
    assert args["--mode"] == "git"
    assert os.path.samefile(args["--git"], GIT)
    assert args["--from-sha"] == st.head_sha and args["--to-sha"] == sha
    assert "--stage" not in args
    assert args["--to-version"] == "0.2.0" and args["--from-version"] == "0.1.0"
    assert args["--base-url"] == "https://127.0.0.1:8123"
    assert args["--log-path"] == str(log_path)
    assert ("--no-dev" in cmd) is (deps == "prod")
    assert started["kwargs"]["stdin"] is subprocess.DEVNULL


def test_tarball_launch_without_a_stage_raises(tmp_path, monkeypatch):
    monkeypatch.setattr(update_check, "REPO", tmp_path)
    monkeypatch.setenv("UV", "/opt/uv")
    st = update_check.UpdateStatus(mode=update_check.MODE_TARBALL, current_version="0.1.0", latest_version="0.2.0")
    with pytest.raises(RuntimeError, match="needs the unpacked stage"):
        update_check.launch(st, None)
