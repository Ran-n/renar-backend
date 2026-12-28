#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.055036
Revised: 2026/12/28 03:01:16.143556

Deploy a release tag of the Python server to a VPS by hand: ``uv run deploy-prod v1.2.3``.

Only for a VPS that still runs the Python server. Where the Rust one runs, as on prod today, it
refuses before anything else: it would run alembic on a database that may already have changes alembic
doesn't know, and start a second server. There, ``sudo renar update`` or the panel's button updates.

The admin panel's Update button is the normal way to update prod. This is
for the releases it can't install (a ``.env`` change that has to land in the
same restart, or a broken button), replacing the copy-pasted ``git archive |
ssh`` recipe that took prod down for 8 minutes at 0.25.0: it unpacked the
new files under the running server, whose reloader restarted on a
half-installed SQLAlchemy and crashed, and then the migration failed on
objects ``renar`` didn't own.

The order makes neither possible again:

1. prepare   (this PC) the tag exists and carries its own version; ``git
             archive`` of it, with none of the server's own files in it
2. preflight (prod, read-only) it isn't the Rust server that runs there; the
             server answers ``GET /``; the app's role owns every database object (alembic/preflight.py's check);
             the current migration revision is noted
3. backup    ``pg_dump`` and a code tarball (``.env`` included) in
             /root/renar-backups
4. upload    the archive is unpacked into /root/renar-deploy/<version>;
             the running server doesn't see it
5. stop      ``systemctl stop``: nothing is replaced while it runs
6. swap      each top-level entry of the release replaces the old one
7. sync      ``uv sync --no-dev --locked``
8. migrate   ``alembic upgrade head`` (one transaction, but a revision's
             autocommit block commits what ran before it)
9. start     ``systemctl start``, then ``GET /`` must report the new
             version within 2 minutes

Steps 1-4 change nothing the server runs, so a failure there just stops.
The backup step checks the new dump with ``pg_restore --list`` before the stop,
and keeps the newest ``KEEP_DEPLOY_BACKUPS`` (10) dumps and code archives on the
server; older ones are deleted.
A failure from step 5 on, or Ctrl+C there, rolls back: stop, ``alembic
downgrade`` to the noted revision when step 8 ran, the old code back from
the tarball, ``uv sync``, start, and ``GET /`` must report the old version.
Each step is killed on the server before this PC stops waiting for it, so
none is still running when the rollback starts. Exit codes: 0 deployed,
1 nothing changed or rolled back, 2 the rollback failed too (prod may be
down; the log says what to restore). ``--check`` runs steps 1 and 2 only.

The SSH host is an alias from ``~/.ssh/config`` (``--host``, default
``$RENAR_PROD_HOST`` or ``renar-prod``), so no address lives in the repo.
"""

import argparse
import datetime as dt
import logging
import os
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

from . import deploy_remote as cmd
from .deploy_release import Release, ownership_sql, prepare
from .deploy_remote import DeployError, Remote, SshRemote
from .secret_key import MIN_SECRET_KEY_CHARS

_log = logging.getLogger(__name__)

DEFAULT_HOST = "renar-prod"
HEALTH_SECONDS = 120
_SHOWN_CHARS = 160  # the ownership query is a page long; its first line is enough in the log
EXIT_OK, EXIT_UNCHANGED, EXIT_DOWN = 0, 1, 2
# The RAISE text of migration e8a69e2d19d3's downgrade, which refuses (changing
# nothing) while a user's total_watch_minutes is above INT32.
REFUSED_DOWNGRADE = "is above the INTEGER range"
# The RAISE text of the irreversible revisions' downgrades (148493887b66, a3f8c1e97b52,
# c4e8a1d07f52), which raise before changing anything.
IRREVERSIBLE_DOWNGRADE = "cannot be reversed"


def _refusal_reason(text: str) -> str | None:
    """Why the database downgrade refused, or None when it failed for another reason."""
    if REFUSED_DOWNGRADE in text:
        return "a user's total_watch_minutes is above 2147483647"
    if IRREVERSIBLE_DOWNGRADE in text:
        return "a migration in this upgrade cannot be reversed"
    return None


def _parts(version: str) -> tuple[int, ...]:
    try:
        return tuple(int(part) for part in version.split("."))
    except ValueError:
        raise DeployError(f"prod reports version {version!r}, not one like 1.2.3") from None


class Deployer:
    """Steps 2-9 and the rollback, against ``remote``."""

    def __init__(self, remote: Remote, release: Release, ownership: str, **timing):
        self.remote, self.release, self.ownership = remote, release, ownership
        self.stamp = timing.get("stamp") or dt.datetime.now(dt.UTC).strftime("%Y%m%d-%H%M%S")
        self.sleep: Callable[[float], None] = timing.get("sleep", time.sleep)
        self.clock: Callable[[], float] = timing.get("clock", time.monotonic)
        self.stage = f"{cmd.STAGE_ROOT}/{release.version}"
        self.old_version = self.old_revision = self.code_backup = None
        self.migrated = False

    def step(self, name: str, command: str, seconds: int = cmd.COMMAND_SECONDS) -> str:
        shown = command if len(command) <= _SHOWN_CHARS else f"{command[:_SHOWN_CHARS]}... ({len(command)} chars)"
        _log.info("[%s] %s", name, " ".join(shown.split()))
        try:
            return self.remote.run(command, seconds)
        except DeployError as exc:
            raise DeployError(f"{name}: {exc}") from None

    def refuse_rust_server(self) -> None:
        if cmd.is_rust_server(self.step("preflight", cmd.rust_service_state())):
            raise DeployError(
                f"the Rust server runs there ({cmd.RUST_SERVICE}), and this command deploys the Python one. "
                "Update it with `sudo renar update` on the server or the Update button of its panel; "
                "nothing was changed."
            )

    def preflight(self) -> None:
        self.refuse_rust_server()
        self.old_version = cmd.version_of(self.step("preflight", cmd.health()))
        if _parts(self.old_version) >= _parts(self.release.version):
            # An older release's migrations don't know prod's newer revision.
            raise DeployError(f"prod already runs {self.old_version}, not older than {self.release.version}")
        self.check_secret_key()
        if foreign := self.step("preflight", cmd.psql_as_app(self.ownership)).strip():
            raise DeployError(f"{cmd.APP_ROLE} doesn't own these objects, so the migration would fail:\n{foreign}")
        self.old_revision = self.step("preflight", cmd.psql("SELECT version_num FROM alembic_version")).strip()
        if not self.old_revision:
            raise DeployError("prod's database has no migration revision to roll back to")
        _log.info("prod runs %s at revision %s", self.old_version, self.old_revision)

    def check_secret_key(self) -> None:
        """Refuse before anything changes when the key in prod's .env would stop
        the server at start-up. Only the key's length and kind come back, never the key."""
        problem = cmd.secret_key_problem(self.step("preflight", cmd.secret_key_shape()))
        if problem:
            raise DeployError(
                f"prod would refuse to start: {problem}. Set a random key of at least "
                f"{MIN_SECRET_KEY_CHARS} characters there, then deploy again; nothing was changed."
            )

    def prepare_server(self) -> None:
        command, self.code_backup = cmd.backup(self.release.version, self.stamp)
        self.step("backup", command, cmd.COPY_SECONDS)
        _log.info("[upload] %s", self.release.archive.name)
        try:
            self.remote.upload(self.release.archive, cmd.unpack(self.stage))
        except DeployError as exc:
            raise DeployError(f"upload: {exc}") from None

    def install(self) -> None:
        self.step("stop", cmd.systemctl("stop"))
        self.step("swap", cmd.swap(self.stage, self.release.entries))
        self.step("sync", cmd.sync(), cmd.COPY_SECONDS)
        # A failed upgrade is one transaction, except that an autocommit block (ALTER TYPE ... ADD
        # VALUE) commits the revisions before it: the downgrade to old_revision undoes those, and is
        # a no-op when nothing was committed.
        self.migrated = True
        self.step("migrate", cmd.alembic("upgrade", "head"), cmd.COPY_SECONDS)
        self.start(self.release.version)

    def start(self, version: str) -> None:
        self.step("start", cmd.systemctl("start"))
        deadline = self.clock() + HEALTH_SECONDS
        problem = "no answer"
        while self.clock() < deadline:
            try:
                running = cmd.version_of(self.remote.run(cmd.health()))
            except DeployError as exc:
                problem = str(exc)
            else:
                if running == version:
                    _log.info("[verify] prod answers with %s", version)
                    return
                problem = f"prod reports {running}, expected {version}"
            self.sleep(2)
        raise DeployError(f"verify: {problem} after {HEALTH_SECONDS} s")

    def rollback(self) -> None:
        # Stopped first: the new code must not serve while its schema goes.
        self.step("rollback-stop", cmd.systemctl("stop"))
        if self.migrated:
            self.downgrade()
        self.step("rollback-restore", cmd.restore(self.code_backup, self.release.entries))
        self.step("rollback-sync", cmd.sync(), cmd.COPY_SECONDS)
        self.start(self.old_version)

    def downgrade(self) -> None:
        try:
            self.step("rollback-migrate", cmd.alembic("downgrade", self.old_revision), cmd.COPY_SECONDS)
        except DeployError as exc:
            reason = _refusal_reason(str(exc))
            if reason is None:
                raise
            raise DeployError(self.refused_downgrade_message(reason)) from exc

    def refused_downgrade_message(self, reason: str) -> str:
        """What to do by hand when the schema can't go back (a migration refuses
        to narrow a total that no longer fits INT32, or has no way back at all).
        The rollback stops there with prod down (exit EXIT_DOWN): the operator
        restores the old code and starts it on the newer schema by hand, with the
        database left where it is; for an irreversible revision they first check
        that the old code still works with that schema."""
        restore = f"{cmd.restore(self.code_backup, self.release.entries)} && {cmd.sync()}"
        dump = cmd.dump_path(self.release.version, self.stamp)
        return (
            f"the database downgrade refused because {reason}; nothing was changed, "
            f"and the database stays on the newer schema (the dump from before the upgrade is {dump}; "
            "restoring it loses what was written since). prod is stopped: "
            f"as root on the server, run: {restore}; then: systemctl start {cmd.SERVICE}; "
            f"then GET / must report {self.old_version} (the code backup is {self.code_backup})"
        )

    def clean_stage(self) -> None:
        try:
            self.step("clean", f"rm -rf {self.stage}")
        except DeployError as exc:
            _log.error("%s; delete it by hand", exc)

    def deploy(self) -> int:
        try:
            self.preflight()
        except DeployError as exc:
            _log.error("deploy stopped before changing prod: %s", exc)
            return EXIT_UNCHANGED
        try:
            return self._install_or_roll_back()
        finally:
            self.clean_stage()

    def _install_or_roll_back(self) -> int:
        try:
            self.prepare_server()
        except DeployError as exc:
            _log.error("deploy stopped before changing prod: %s", exc)
            return EXIT_UNCHANGED
        try:
            self.install()
        except (Exception, KeyboardInterrupt) as exc:
            # Any failure after the stop, Ctrl+C included, would leave prod down:
            # roll back as for a failure, whatever the exception type.
            reason = "interrupted" if isinstance(exc, KeyboardInterrupt) else exc
            _log.error("deploy failed (%s); rolling back to %s", reason, self.old_version)
            try:
                self.rollback()
            except (Exception, KeyboardInterrupt) as again:
                _log.error("rollback failed (%s): prod may be down; restore %s by hand", again, self.code_backup)
                return EXIT_DOWN
            _log.error("rolled back: prod runs %s again", self.old_version)
            return EXIT_UNCHANGED
        _log.info("deployed %s (was %s); backups: %s", self.release.version, self.old_version, self.code_backup)
        return EXIT_OK


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="deploy-prod", description="Deploy a release tag of the Python server to a VPS that runs it."
    )
    parser.add_argument("tag", help="the release tag, e.g. v1.2.3")
    parser.add_argument("--host", default=os.environ.get("RENAR_PROD_HOST", DEFAULT_HOST))
    parser.add_argument("--repo", type=Path, default=Path.cwd(), help="the renar-backend checkout")
    parser.add_argument("--check", action="store_true", help="only check the tag and prod; change nothing")
    args = parser.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
    with tempfile.TemporaryDirectory(prefix="renar-deploy-") as work:
        try:
            release = prepare(args.repo, args.tag, Path(work))
            deployer = Deployer(SshRemote(args.host), release, ownership_sql(args.repo, args.tag, Path(work)))
            if args.check:
                deployer.preflight()
                _log.info("check passed: %s can replace %s", release.version, deployer.old_version)
                return EXIT_OK
        except DeployError as exc:
            _log.error("deploy stopped before changing prod: %s", exc)
            return EXIT_UNCHANGED
        return deployer.deploy()


def run() -> None:
    raise SystemExit(main())
