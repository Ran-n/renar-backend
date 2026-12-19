#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/15 00:19:55.818208
Revised: 2026/12/19 23:05:10.783401

Admin moderation of user reports: reported reviews (with delete) and
reported users (with a link to the user's admin page, where ban and edit
live). Either kind's reports can be dismissed. Comment reports are shown on
the Comment Manager (moderation.py). The decisions themselves are in
moderation/content_measures.py, shared with the server's commands.
"""

import html
import logging
from dataclasses import dataclass

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException, Request
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy import func
from sqlalchemy.orm import Session, joinedload

from ...database import get_db
from ...models import Review, ReviewReport, User, UserReport
from ...moderation import content_measures
from ...users.auth import require_admin as _require_admin
from ._html import _P, _fmt_ts, _usage_page, confirm_attr
from ._moderation_form import DecisionForm, decision_form, dismissal_fields, measure_fields
from ._refusal import http_refusals
from ._user_roles import out_of_reach

router = APIRouter()
_log = logging.getLogger(__name__)

# How many of a target's latest report reasons a row shows.
_LATEST_REASONS = 3
_PAGE_LIMIT = 500

_FLAG_ICON = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"'
    ' stroke-width="2" stroke-linecap="round" stroke-linejoin="round">'
    '<path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z"/>'
    '<line x1="4" y1="22" x2="4" y2="15"/>'
    "</svg>"
)


def count_cell(count: int) -> str:
    return f'<span style="color:var(--red);font-weight:600">&#x2691; {count}</span>'


def reasons_cell(reasons: list[str]) -> str:
    """The latest non-empty reasons, one per line; a dash when nobody gave one."""
    shown = [html.escape(r) for r in reasons if r][:_LATEST_REASONS]
    return "<br>".join(shown) if shown else "&mdash;"


def latest_reasons(db: Session, model: type, target_column, *, target_ids: list[int]) -> dict[int, list[str]]:
    """`{target_id: [reason, ...]}` newest first, for the targets on the page
    (one query, not one per row)."""
    reasons: dict[int, list[str]] = {}
    if not target_ids:
        return reasons
    rows = (
        db.query(target_column, model.reason)
        .filter(target_column.in_(target_ids))
        .order_by(model.created_at.desc(), model.id.desc())
        .all()
    )
    for target_id, reason in rows:
        reasons.setdefault(target_id, []).append(reason)
    return reasons


@dataclass(frozen=True)
class _ReportRows:
    """A report table's columns, its rows of markup, and its empty-state text."""

    headers: list[str]
    rows: str
    empty: str


def _table(title: str, total: int, table: _ReportRows) -> str:
    head = "".join(f"<th>{h}</th>" for h in table.headers)
    body = table.rows or f'<tr><td colspan="{len(table.headers)}" class="empty">{table.empty}</td></tr>'
    return f"""
    <div class="card">
      <div class="card-header">
        <h2 class="card-title">{title}</h2>
        <span class="pill">{total} reported</span>
      </div>
      <div style="overflow-x:auto">
      <table>
        <thead><tr>{head}</tr></thead>
        <tbody>{body}</tbody>
      </table>
      </div>
    </div>"""


def _review_actions(review: Review) -> str:
    message = f"Delete this review by [{review.author.username}]? They get an e-mail with the reason."
    return f"""<form method="post" action="{_P}/reported-reviews/{review.id}/delete"
                  {confirm_attr(message)}
                  style="display:contents">
              {measure_fields()}
              <button class="btn-sm btn-purge" type="submit">Delete</button>
            </form>
            <form method="post" action="{_P}/reported-reviews/{review.id}/dismiss" style="display:contents">
              {dismissal_fields()}
              <button class="btn-sm" type="submit">Dismiss reports</button>
            </form>"""


def _render_reported_reviews(
    reviews: list[tuple[Review, int]], reasons: dict[int, list[str]], locked: frozenset[int]
) -> str:
    """``locked``: the authors the viewer can't act on."""
    rows = ""
    for review, count in reviews:
        name = review.author.username
        title_esc = html.escape(review.title_ref.title) if review.title_ref else "(deleted title)"
        rows += f"""
        <tr>
          <td class="td-label"><a class="td-link" href="{_P}/users/{review.user_id}">{html.escape(name)}</a></td>
          <td class="td-email">{title_esc}</td>
          <td><div class="td-text">{html.escape(review.text)}</div></td>
          <td class="td-count">{count_cell(count)}</td>
          <td><div class="td-text">{reasons_cell(reasons.get(review.id, []))}</div></td>
          <td class="td-ts">{_fmt_ts(review.created_at)}</td>
          <td><div class="td-actions">{"" if review.user_id in locked else _review_actions(review)}</div></td>
        </tr>"""
    headers = ["Author", "Title", "Review", "Reports", "Latest reasons", "Posted", ""]
    inner = _table("Reported reviews", len(reviews), _ReportRows(headers, rows, "No reported reviews"))
    return _usage_page("Reported Reviews", _FLAG_ICON, (_P, "Admin"), inner=inner)


def _profile_actions(user: User) -> str:
    return f"""<form method="post" action="{_P}/reported-users/{user.id}/dismiss" style="display:contents">
              {dismissal_fields()}
              <button class="btn-sm" type="submit">Dismiss reports</button>
            </form>"""


def _render_reported_users(users: list[tuple[User, int]], reasons: dict[int, list[str]], locked: frozenset[int]) -> str:
    """``locked``: the accounts the viewer can't act on."""
    rows = ""
    for user, count in users:
        name_esc = html.escape(user.username)
        rows += f"""
        <tr>
          <td class="td-label"><a class="td-link" href="{_P}/users/{user.id}">{name_esc}</a></td>
          <td class="td-count">{count_cell(count)}</td>
          <td><div class="td-text">{reasons_cell(reasons.get(user.id, []))}</div></td>
          <td class="td-ts">{_fmt_ts(user.created_at)}</td>
          <td><div class="td-actions">{"" if user.id in locked else _profile_actions(user)}</div></td>
        </tr>"""
    headers = ["User", "Reports", "Latest reasons", "Joined", ""]
    inner = _table("Reported users", len(users), _ReportRows(headers, rows, "No reported users"))
    return _usage_page("Reported Users", _FLAG_ICON, (_P, "Admin"), inner=inner)


@router.get("/reported-reviews", response_class=HTMLResponse, include_in_schema=False)
def list_reported_reviews(
    request: Request,
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    """Every review with at least one report, most reported first."""
    counts = (
        db.query(ReviewReport.review_id, func.count().label("n"))
        .group_by(ReviewReport.review_id)
        .order_by(func.count().desc(), ReviewReport.review_id.desc())
        .limit(_PAGE_LIMIT)
        .all()
    )
    ids = [review_id for review_id, _n in counts]
    reviews_by_id = {
        r.id: r
        for r in db.query(Review)
        .options(joinedload(Review.author), joinedload(Review.title_ref))
        .filter(Review.id.in_(ids))
        .all()
    }
    # one deleted between the two queries is simply gone from the list
    reviews = [(reviews_by_id[review_id], n) for review_id, n in counts if review_id in reviews_by_id]
    reasons = latest_reasons(db, ReviewReport, ReviewReport.review_id, target_ids=ids)
    locked = out_of_reach(db, request.state.admin.role, [review.user_id for review, _n in reviews])
    return _render_reported_reviews(reviews, reasons, locked)


def _review_or_404(db: Session, review_id: int) -> Review:
    review = db.get(Review, review_id)
    if not review:
        raise HTTPException(status_code=404, detail="Review not found")
    return review


@router.post("/reported-reviews/{review_id}/delete", include_in_schema=False)
def delete_reported_review(
    review_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(decision_form),
    db: Session = Depends(get_db),
):
    review = _review_or_404(db, review_id)
    with http_refusals():
        author_id = content_measures.delete_review(db, review, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s deleted review id=%s author id=%s", decision.admin_user, review_id, author_id)
    return RedirectResponse(f"{_P}/reported-reviews", status_code=303)


@router.post("/reported-reviews/{review_id}/dismiss", include_in_schema=False)
def dismiss_review_reports(
    review_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(decision_form),
    db: Session = Depends(get_db),
):
    """Keep the review, clear its reports, and tell each reporter no rule
    was broken (DSA art. 16(5))."""
    review = _review_or_404(db, review_id)
    with http_refusals():
        told = content_measures.dismiss_review_reports(db, review, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s dismissed %d report(s) on review id=%s", decision.admin_user, told, review_id)
    return RedirectResponse(f"{_P}/reported-reviews", status_code=303)


@router.get("/reported-users", response_class=HTMLResponse, include_in_schema=False)
def list_reported_users(
    request: Request,
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    """Every user whose profile has at least one report, most reported first."""
    counts = (
        db.query(UserReport.reported_user_id, func.count().label("n"))
        .group_by(UserReport.reported_user_id)
        .order_by(func.count().desc(), UserReport.reported_user_id.desc())
        .limit(_PAGE_LIMIT)
        .all()
    )
    ids = [user_id for user_id, _n in counts]
    users_by_id = {u.id: u for u in db.query(User).filter(User.id.in_(ids)).all()}
    users = [(users_by_id[user_id], n) for user_id, n in counts if user_id in users_by_id]
    reasons = latest_reasons(db, UserReport, UserReport.reported_user_id, target_ids=ids)
    return _render_reported_users(users, reasons, out_of_reach(db, request.state.admin.role, ids))


@router.post("/reported-users/{user_id}/dismiss", include_in_schema=False)
def dismiss_profile_reports(
    user_id: int,
    background_tasks: BackgroundTasks,
    decision: DecisionForm = Depends(decision_form),
    db: Session = Depends(get_db),
):
    """Clear the profile's reports and tell each reporter no rule was broken
    (DSA art. 16(5))."""
    with http_refusals():
        told = content_measures.dismiss_profile_reports(db, user_id, decision.ruling, background_tasks=background_tasks)
    _log.info("admin=%s dismissed %d report(s) on user id=%s", decision.admin_user, told, user_id)
    return RedirectResponse(f"{_P}/reported-users", status_code=303)
