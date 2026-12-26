#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:24.128814
Revised: 2026/12/26 01:09:50.815737

Site-wide switches, run on the server host (over SSH on prod): the same
functions as the admin panel's Site Settings, Periodic Tasks, Premium
Features and Legal notices pages.

``uv run site-setting`` lists the settings, ``site-setting <name>`` shows
one and ``site-setting <name> <value>`` changes it, with the page's bounds
and checks (site_settings_edit.py; on/off, true/false or 1/0 for a switch,
comma-separated for a list). ``site-task [<key> [on|off]]`` shows or
switches the background tasks (task_runs.py) and ``site-task-interval <key>
<minutes>`` sets one's poll interval. ``site-premium [<feature> [on|off]]``
shows or switches a premium perk for everyone (users/premium.py).
``legal-notices-send --owner-approved`` tells every account not told yet
that the legal texts changed (legal_notices.py) and prints the outcome.

The running server reads a changed setting, task or perk again within
5 seconds.
"""

import logging

from pydantic import ValidationError
from sqlalchemy.orm import Session

from . import cli_support as cli
from .refusal import ActionRefused

_log = logging.getLogger(__name__)
_SEEN_SOON = "The running server uses it within 5 seconds."
_STATES = {"on": True, "off": False}


def _lines(values: dict[str, object]) -> str:
    return "\n".join(f"{name} = {value}" for name, value in values.items())


def _validated(values: dict[str, object], name: str):
    from .site_settings_edit import SiteSettingsForm

    try:
        return SiteSettingsForm.model_validate(values)
    except ValidationError as exc:
        raise ActionRefused(422, f"{name}: {exc.errors()[0]['msg']}") from exc


def _change_setting(db: Session, name: str, value: str) -> str:
    from . import site_settings, site_settings_edit

    ss = site_settings.get_site_settings(db)
    loaded = site_settings_edit.fingerprint(ss)
    form = _validated({**site_settings_edit.stored_form(ss), name: value}, name)
    saved = site_settings_edit.save(db, form, loaded)
    if saved.confirmed:
        _log.info("admin=%s disabled email confirmation: bulk-confirmed %d accounts", cli.SHELL, saved.confirmed)
    for changed, old, new in saved.changes:
        _log.info("admin=%s changed site setting %s: %r -> %r", cli.SHELL, changed, old, new)
    if not saved.changes:
        return f"{name} = {site_settings_edit.stored_form(ss)[name]} (unchanged)"
    return f"{name} = {site_settings_edit.stored_form(ss)[name]}\n{_SEEN_SOON}"


def setting_main(argv: list[str] | None = None) -> int:
    from . import site_settings, site_settings_edit

    parser = cli.parser("site-setting", "Show the site settings, or change one.")
    parser.add_argument("name", nargs="?")
    parser.add_argument("value", nargs="?")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        stored = site_settings_edit.stored_form(site_settings.get_site_settings(db))
        if args.name is None:
            return _lines(stored)
        if args.name not in stored:
            raise ActionRefused(422, f"no site setting is called {args.name!r}")
        if args.value is None:
            return _lines({args.name: stored[args.name]})
        return _change_setting(db, args.name, args.value)

    return cli.run("site-setting", act)


def _task_line(key: str) -> str:
    from . import task_runs

    state = "on" if task_runs.is_enabled(key) else "off"
    return f"{key} = {state}, every {task_runs.get_interval_minutes(key)} min"


def task_main(argv: list[str] | None = None) -> int:
    from . import task_runs

    parser = cli.parser("site-task", "Show the background tasks, or switch one on or off.")
    parser.add_argument("key", nargs="?")
    parser.add_argument("state", nargs="?", choices=sorted(_STATES))
    args = parser.parse_args(argv)

    def act(_db: Session) -> str:
        if args.key is None:
            return "\n".join(_task_line(spec.key) for spec in task_runs.TASKS)
        task_runs.require_known(args.key)
        if args.state is None:
            return _task_line(args.key)
        task_runs.switch(args.key, enabled=_STATES[args.state])
        _log.info("admin=%s set periodic task %s enabled=%s", cli.SHELL, args.key, _STATES[args.state])
        return f"{_task_line(args.key)}\n{_SEEN_SOON}"

    return cli.run("site-task", act)


def task_interval_main(argv: list[str] | None = None) -> int:
    from . import task_runs

    parser = cli.parser("site-task-interval", "Set how often a background task runs.")
    parser.add_argument("key")
    parser.add_argument("minutes", type=int)
    args = parser.parse_args(argv)

    def act(_db: Session) -> str:
        task_runs.change_interval(args.key, args.minutes)
        _log.info("admin=%s set periodic task %s interval=%d min", cli.SHELL, args.key, args.minutes)
        return f"{_task_line(args.key)}\n{_SEEN_SOON}"

    return cli.run("site-task-interval", act)


def premium_main(argv: list[str] | None = None) -> int:
    from . import site_settings
    from .users import premium

    parser = cli.parser("site-premium", "Show the premium perks, or switch one on or off for everyone.")
    parser.add_argument("feature", nargs="?")
    parser.add_argument("state", nargs="?", choices=sorted(_STATES))
    args = parser.parse_args(argv)

    def state_of(db: Session, feature: str) -> str:
        on = getattr(site_settings.get_site_settings(db), f"premium_{feature}_enabled")
        return f"{feature} = {'on' if on else 'off'}"

    def act(db: Session) -> str:
        if args.feature is None:
            return "\n".join(state_of(db, feature) for feature in premium.PREMIUM_FEATURES)
        if args.state is None:
            if args.feature not in premium.PREMIUM_FEATURES:
                raise ActionRefused(422, "Unknown premium feature")
            return state_of(db, args.feature)
        premium.switch_feature(db, args.feature, enabled=_STATES[args.state])
        _log.info("admin=%s set premium feature %s enabled=%s", cli.SHELL, args.feature, _STATES[args.state])
        return f"{state_of(db, args.feature)}\n{_SEEN_SOON}"

    return cli.run("site-premium", act)


def legal_notices_main(argv: list[str] | None = None) -> int:
    from . import legal_notices

    parser = cli.parser("legal-notices-send", "Tell every account not told yet that the legal texts changed.")
    parser.add_argument("--owner-approved", action="store_true", help="the owner approved this text (required)")
    args = parser.parse_args(argv)

    def act(db: Session) -> str:
        if not args.owner_approved:
            raise ActionRefused(422, "confirm the owner approved the text with --owner-approved")
        _log.warning("admin %s started sending the legal notices", cli.SHELL)
        o = legal_notices.send_all(db)
        errors = f" {'; '.join(o.errors)}." if o.errors else ""
        return (
            f"{o.recorded} accounts told ({o.notified} in the app), "
            f"{o.emailed} e-mails sent, {o.email_failed} failed.{errors}"
        )

    return cli.run("legal-notices-send", act)


setting = cli.entry(setting_main)
task = cli.entry(task_main)
task_interval = cli.entry(task_interval_main)
premium = cli.entry(premium_main)
legal_notices_send = cli.entry(legal_notices_main)
