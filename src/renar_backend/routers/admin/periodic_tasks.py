#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/12/13 22:17:16.129532

Admin periodic-tasks page: cards grouped by media type (TV Shows, Films,
Security), one card per background task, each with its own enable toggle,
editable poll interval, and run status (ok/error/skipped, last run, next
run estimate). Every task is independently controllable — see task_runs.py.
"""

import html
import logging
from datetime import timedelta

from fastapi import APIRouter, Depends, Form
from fastapi.responses import HTMLResponse, RedirectResponse

from ... import task_runs
from ...models import PeriodicTaskRun
from ...users.auth import require_admin as _require_admin
from ._html import (
    _BASE_CSS,
    _FAVICON,
    _P,
    _PAGE_CSS,
    _RESPONSIVE_CSS,
    _SWITCH_CSS,
    _fmt_ts,
    _logout_button,
    toggle_switch,
)
from ._refusal import http_refusals

router = APIRouter()
_log = logging.getLogger(__name__)

_MIN_INTERVAL = task_runs.INTERVAL_MIN
_MAX_INTERVAL = task_runs.INTERVAL_MAX

_TASKS_CSS = """
    .task-section { margin-bottom: 1.75rem; }
    .task-section-title {
      font-size: .72rem; font-weight: 600; letter-spacing: .08em; text-transform: uppercase;
      color: var(--text-3); margin-bottom: .7rem;
    }
    .task-grid {
      display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
      gap: 1rem;
    }
    .task-card {
      background: var(--surface); border: 1px solid var(--border);
      border-radius: 12px; padding: 1.1rem 1.25rem;
      display: flex; flex-direction: column; gap: .7rem;
    }
    .task-card.disabled .task-label { color: var(--text-2); }
    .task-card-head { display: flex; align-items: flex-start; justify-content: space-between; gap: .75rem; }
    .task-label { font-size: .88rem; font-weight: 600; color: var(--text); }
    .task-desc { font-size: .74rem; color: var(--text-3); margin-top: .2rem; line-height: 1.4; }

    .task-card-sep { height: 1px; background: var(--border-sub); }
    .task-status-row { display: flex; align-items: center; gap: .45rem; font-size: .82rem; font-weight: 600; }
    .task-dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
    .task-ts { font-size: .72rem; color: var(--text-3); font-weight: 400; }
    .task-detail { font-size: .74rem; color: var(--text-2); line-height: 1.4; }

    .task-interval-row { display: flex; align-items: center; gap: .5rem; }
    .task-interval-row label { font-size: .72rem; color: var(--text-2); }
    .task-interval-input {
      background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 7px; padding: .3rem .5rem; font-size: .82rem; font-family: inherit;
      width: 72px;
    }
    .task-interval-input:focus { outline: none; border-color: var(--accent); }
    .task-interval-row span.unit { font-size: .72rem; color: var(--text-2); }
    .task-btn-save {
      background: var(--border-sub); border: 1px solid var(--border); color: var(--text);
      border-radius: 7px; padding: .3rem .8rem; font-size: .76rem; font-weight: 500; margin-left: auto;
    }
    .task-btn-save:hover { background: var(--border); border-color: var(--text-3); }
"""

_STATUS_DOT = {"ok": "var(--green)", "error": "var(--red)", "skipped": "var(--off)"}
_STATUS_LABEL = {"ok": "OK", "error": "Error", "skipped": "Skipped"}


def _task_interval(spec: task_runs.TaskSpec, run: PeriodicTaskRun | None) -> int:
    return run.interval_minutes if run is not None and run.interval_minutes is not None else spec.interval_minutes


def _task_status(spec: task_runs.TaskSpec, run: PeriodicTaskRun | None) -> tuple[str, str, str, str]:
    """(status label, dot colour, last-run time, detail line) of one task."""
    if run is not None and not run.enabled:
        return "Disabled", "var(--off)", "&mdash;", ""
    if run is None or run.last_finished_at is None:
        return "Never run", "var(--off)", "&mdash;", ""
    status = _STATUS_LABEL.get(run.last_status, html.escape((run.last_status or "").title()))
    dot = _STATUS_DOT.get(run.last_status, "var(--off)")
    detail = html.escape(run.last_detail or "")
    if run.last_status == "ok":
        next_run = run.last_finished_at + timedelta(minutes=_task_interval(spec, run))
        next_note = f"next around {_fmt_ts(next_run)}"
        detail = f"{detail} &middot; {next_note}" if detail else next_note
    return status, dot, _fmt_ts(run.last_finished_at), detail


def _task_card(spec: task_runs.TaskSpec, run: PeriodicTaskRun | None) -> str:
    enabled = run.enabled if run is not None else True
    interval = _task_interval(spec, run)
    status, dot, ts, detail = _task_status(spec, run)

    return f"""
      <div class="task-card{"" if enabled else " disabled"}">
        <div class="task-card-head">
          <div>
            <div class="task-label">{html.escape(spec.label)}</div>
            <div class="task-desc">{html.escape(spec.desc)}</div>
          </div>
          <form method="post" action="{_P}/periodic-tasks/toggle" style="display:contents">
            <input type="hidden" name="task_key" value="{html.escape(spec.key)}">
            <input type="hidden" name="value" value="{0 if enabled else 1}">
            {toggle_switch(f'{"checked" if enabled else ""} onchange="this.form.requestSubmit()"', spec.label)}
          </form>
        </div>
        <div class="task-card-sep"></div>
        <div class="task-status-row"><span class="task-dot" style="background:{dot}"></span>{status}
          <span class="task-ts">&middot; {ts}</span>
        </div>
        {f'<div class="task-detail">{detail}</div>' if detail else ""}
        <div class="task-card-sep"></div>
        <form class="task-interval-row" method="post" action="{_P}/periodic-tasks/interval">
          <input type="hidden" name="task_key" value="{html.escape(spec.key)}">
          <label for="interval-{spec.key}">Every</label>
          <input class="task-interval-input" type="number" id="interval-{spec.key}" name="minutes"
                 value="{interval}" min="{_MIN_INTERVAL}" max="{_MAX_INTERVAL}" required>
          <span class="unit">min</span>
          <button class="task-btn-save" type="submit">Save</button>
        </form>
      </div>"""


def _render_periodic_tasks(runs: dict) -> str:
    # One section per group, in the order a group first appears: TASKS is not
    # sorted by group, and groupby would repeat a section for each run of it.
    groups: dict[str, list] = {}
    for spec in task_runs.TASKS:
        groups.setdefault(spec.group, []).append(spec)
    sections = ""
    for group_name, specs in groups.items():
        cards = "".join(_task_card(spec, runs.get(spec.key)) for spec in specs)
        sections += (
            f'<div class="task-section"><div class="task-section-title">{html.escape(group_name)}</div>'
            f'<div class="task-grid">{cards}</div></div>'
        )

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Periodic Tasks &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_SWITCH_CSS}{_TASKS_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">&#x23F1;</div>
      <div class="brand">
        <span class="brand-name">Periodic Tasks</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}">Admin</a>
    {_logout_button()}
  </header>

  <div class="page">
    {sections}
  </div>

</body>
</html>"""


@router.get("/periodic-tasks", response_class=HTMLResponse, include_in_schema=False)
def admin_periodic_tasks(_: str = Depends(_require_admin)):
    return _render_periodic_tasks(task_runs.list_runs())


@router.post("/periodic-tasks/toggle", include_in_schema=False)
def toggle_periodic_task(
    task_key: str = Form(...),
    value: str = Form(...),
    admin_user: str = Depends(_require_admin),
):
    with http_refusals():
        task_runs.switch(task_key, enabled=value == "1")
    _log.info("admin=%s set periodic task %s enabled=%s", admin_user, task_key, value == "1")
    return RedirectResponse(f"{_P}/periodic-tasks", status_code=303)


@router.post("/periodic-tasks/interval", include_in_schema=False)
def set_periodic_task_interval(
    task_key: str = Form(...),
    minutes: int = Form(..., ge=_MIN_INTERVAL, le=_MAX_INTERVAL),
    admin_user: str = Depends(_require_admin),
):
    with http_refusals():
        task_runs.change_interval(task_key, minutes)
    _log.info("admin=%s set periodic task %s interval=%d min", admin_user, task_key, minutes)
    return RedirectResponse(f"{_P}/periodic-tasks", status_code=303)
