#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/11/25 11:01:03.495984

Admin moderation: comment review/deletion and banned-IP management.
"""

import html
import logging
from dataclasses import dataclass

from fastapi import APIRouter, BackgroundTasks, Depends, Form, HTTPException, Query
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy import func, select
from sqlalchemy.orm import Session, aliased, joinedload

from ...database import get_db
from ...models import BannedIP, Comment, CommentLike, CommentReport, ModerationAction, Strike, Title, User
from ...moderation.decisions import Measure, comment_reporters, record_and_notify
from ...users import security as _security
from ...users.auth import require_admin as _require_admin
from ._html import (
    _BASE_CSS,
    _FAVICON,
    _P,
    _PAGE_CSS,
    _RESPONSIVE_CSS,
    _fmt_ts,
    _logout_button,
    avatar_letter,
    confirm_attr,
)
from ._moderation_form import dismissal_fields, measure_fields, parse_reason
from .reports import count_cell, latest_reasons, reasons_cell

router = APIRouter()
_log = logging.getLogger(__name__)

_PAGE_LIMIT = 500


@dataclass(frozen=True)
class _CommentPage:
    """What the Comment Manager shows; the maps are keyed by comment id."""

    comments: list[Comment]
    total: int
    filter_user: User | None
    targets: dict[int, str]
    likes: dict[int, int]
    reports: dict[int, int]
    reasons: dict[int, list[str]]

    @property
    def query(self) -> str:
        return f"?user_id={self.filter_user.id}" if self.filter_user else ""


def _root_scopes(db: Session, comment_ids: list[int]) -> dict[int, tuple[int, int | None, int | None]]:
    """``{comment id: (title_id, season, episode)}`` of each comment's thread.
    Only a thread's root stores them, so replies walk up to it, all in one
    query (social/comment_threads.py has the one-comment version)."""
    base = (
        select(Comment.id.label("shown_id"), Comment.parent_id, Comment.title_id, Comment.season, Comment.episode)
        .where(Comment.id.in_(comment_ids))
        .cte(name="shown_ancestry", recursive=True)
    )
    parent = aliased(Comment)
    ancestry = base.union_all(
        select(base.c.shown_id, parent.parent_id, parent.title_id, parent.season, parent.episode).where(
            parent.id == base.c.parent_id
        )
    )
    rows = db.execute(select(ancestry).where(ancestry.c.title_id.isnot(None))).all()
    return {r.shown_id: (r.title_id, r.season, r.episode) for r in rows}


def _target_cell(c: Comment, title: Title | None, scope: tuple[int, int | None, int | None]) -> str:
    """Human-readable target cell: media-type pill + title (+ SxEy scope)."""
    _, season, episode = scope
    label = html.escape(title.title) if title else "(deleted title)"
    if season is not None and episode is not None:
        label += f' <span class="td-count">S{season}E{episode}</span>'
    if c.parent_id is not None:
        label += ' <span class="td-count">&#x21B3; reply</span>'
    type_label = html.escape(title.media_type.value.replace("_", " ")) if title else ""
    return f'<span class="type-pill">{type_label}</span> {label}'


def _comment_targets(db: Session, comments: list[Comment]) -> dict[int, str]:
    """Every shown comment's target cell, in two queries however many there
    are. A comment deleted since the page read it has none."""
    scopes = _root_scopes(db, [c.id for c in comments])
    title_ids = {title_id for title_id, _, _ in scopes.values()}
    titles = {t.id: t for t in db.query(Title).filter(Title.id.in_(title_ids)).all()}
    shown = [c for c in comments if c.id in scopes]
    return {c.id: _target_cell(c, titles.get(scopes[c.id][0]), scopes[c.id]) for c in shown}


def _dismiss_form(comment_id: int, q: str) -> str:
    return (
        f'<form method="post" action="{_P}/comments/{comment_id}/dismiss-reports{q}" style="display:contents">'
        f'{dismissal_fields()}<button class="btn-sm" type="submit">Dismiss reports</button></form>'
    )


def _comment_actions(c: Comment, page: _CommentPage) -> str:
    message = f"Delete this comment by [{c.author.username}]? They get an e-mail with the reason."
    dismiss = _dismiss_form(c.id, page.query) if page.reports.get(c.id) else ""
    return (
        f'<form method="post" action="{_P}/comments/{c.id}/delete{page.query}" {confirm_attr(message)}'
        f' style="display:contents">{measure_fields()}'
        f'<button class="btn-sm btn-purge" type="submit">Delete</button></form>{dismiss}'
    )


def _author_cell(author: User) -> str:
    if author.avatar:
        avatar = f'<img class="avatar" src="{html.escape(author.avatar)}" alt="">'
    else:
        avatar = f'<span class="avatar-fallback">{avatar_letter(author.username)}</span>'
    link = f'<a class="td-link" href="{_P}/comments?user_id={author.id}">{html.escape(author.username)}</a>'
    return f'<div class="user-cell">{avatar}<span>{link}</span></div>'


def _comment_row(c: Comment, page: _CommentPage) -> str:
    n_reports = page.reports.get(c.id, 0)
    report_cell = f"{count_cell(n_reports)}<br>{reasons_cell(page.reasons.get(c.id, []))}" if n_reports else "0"
    return f"""
        <tr>
          <td class="td-label">{_author_cell(c.author)}</td>
          <td class="td-email">{page.targets[c.id]}</td>
          <td><div class="td-text">{html.escape(c.text)}</div></td>
          <td class="td-count">{page.likes.get(c.id, 0)}</td>
          <td class="td-count"><div class="td-text">{report_cell}</div></td>
          <td class="td-ts">{_fmt_ts(c.created_at)}</td>
          <td><div class="td-actions">{_comment_actions(c, page)}</div></td>
        </tr>"""


def _render_comments(page: _CommentPage) -> str:
    rows = "".join(_comment_row(c, page) for c in page.comments if c.id in page.targets)
    comments, total, filter_user = page.comments, page.total, page.filter_user

    empty_row = '<tr><td colspan="7" class="empty">No comments</td></tr>' if not rows else ""
    filter_pill = ""
    if filter_user:
        filter_pill = (
            f'<span class="pill">by {html.escape(filter_user.username)}</span>'
            f'<a class="admin-pill" href="{_P}/comments">Clear filter</a>'
        )
    truncated_pill = (
        f'<span class="pill">showing {len(comments)}, reported ones first</span>' if len(comments) < total else ""
    )

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Comment Manager &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">&#x1F4AC;</div>
      <div class="brand">
        <span class="brand-name">Comment Manager</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}">Admin</a>
    {_logout_button()}
  </header>

  <div class="page">
    <div class="card">
      <div class="card-header">
        <h2 class="card-title">Comments</h2>
        <span class="pill">{total} total</span>
        {truncated_pill}
        {filter_pill}
      </div>
      <div style="overflow-x:auto">
      <table>
        <thead>
          <tr>
            <th>Author</th>
            <th>Target</th>
            <th>Comment</th>
            <th>Likes</th>
            <th>Reports</th>
            <th>Posted</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {rows}{empty_row}
        </tbody>
      </table>
      </div>
    </div>
  </div>

</body>
</html>"""


def _render_bans(bans: list[BannedIP]) -> str:
    rows = ""
    for b in sorted(bans, key=lambda b: b.created_at or "", reverse=True):
        ip_esc = html.escape(b.ip)
        rows += f"""
        <tr>
          <td class="td-label">{ip_esc}</td>
          <td class="td-email">{html.escape(b.reason)}</td>
          <td class="td-ts">{_fmt_ts(b.created_at)}</td>
          <td><div class="td-actions">
            <form method="post" action="{_P}/bans/{b.id}/delete"
                  {confirm_attr(f"Lift the permanent ban on [{b.ip}]?")}
                  style="display:contents">
              <button class="btn-sm btn-purge" type="submit">Unban</button>
            </form>
          </div></td>
        </tr>"""

    empty_row = '<tr><td colspan="4" class="empty">No banned IPs</td></tr>' if not rows else ""

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Banned IPs &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"
             stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>
          <line x1="9" y1="9" x2="15" y2="15"/>
          <line x1="15" y1="9" x2="9" y2="15"/>
        </svg>
      </div>
      <div class="brand">
        <span class="brand-name">Banned IPs</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}">Admin</a>
    {_logout_button()}
  </header>

  <div class="page">
    <div class="card">
      <div class="card-header">
        <h2 class="card-title">Permanently banned IPs</h2>
        <span class="pill">{len(bans)} entries</span>
      </div>
      <div style="overflow-x:auto">
      <table>
        <thead>
          <tr><th>IP</th><th>Reason</th><th>Banned</th><th></th></tr>
        </thead>
        <tbody>
          {rows}{empty_row}
        </tbody>
      </table>
      </div>
    </div>
  </div>

</body>
</html>"""


@router.get("/comments", response_class=HTMLResponse, include_in_schema=False)
def list_comments(
    user_id: int | None = Query(default=None, ge=1),
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    query = db.query(Comment).options(joinedload(Comment.author))
    filter_user = None
    if user_id is not None:
        filter_user = db.get(User, user_id)
        if not filter_user:
            raise HTTPException(status_code=404, detail="User not found")
        query = query.filter(Comment.user_id == user_id)
    total = query.count()
    reports = select(CommentReport.comment_id, func.count().label("n")).group_by(CommentReport.comment_id).subquery()
    # Reported comments first: one older than the newest _PAGE_LIMIT would
    # otherwise never show up, and its reporters never get an answer.
    comments = (
        query.outerjoin(reports, reports.c.comment_id == Comment.id)
        .order_by(func.coalesce(reports.c.n, 0).desc(), Comment.created_at.desc(), Comment.id.desc())
        .limit(_PAGE_LIMIT)
        .all()
    )
    shown_ids = [c.id for c in comments]
    return _render_comments(
        _CommentPage(
            comments=comments,
            total=total,
            filter_user=filter_user,
            targets=_comment_targets(db, comments),
            likes=_counts(db, CommentLike.comment_id, shown_ids),
            reports=_counts(db, CommentReport.comment_id, shown_ids),
            reasons=latest_reasons(db, CommentReport, CommentReport.comment_id, shown_ids),
        )
    )


def _counts(db: Session, column, shown_ids: list[int]) -> dict[int, int]:
    """Rows per comment, scoped to the comments shown: a full GROUP BY would
    scan the whole table as the corpus grows."""
    return dict(db.query(column, func.count()).filter(column.in_(shown_ids)).group_by(column).all())


def _comment_or_404(db: Session, comment_id: int) -> Comment:
    comment = db.get(Comment, comment_id)
    if not comment:
        raise HTTPException(status_code=404, detail="Comment not found")
    return comment


def _back_to_comments(user_id: int | None) -> RedirectResponse:
    return RedirectResponse(f"{_P}/comments" + (f"?user_id={user_id}" if user_id else ""), status_code=303)


@router.post("/comments/{comment_id}/delete", include_in_schema=False)
def delete_comment(
    comment_id: int,
    background_tasks: BackgroundTasks,
    reason: str = Form(default=""),
    details: str = Form(default=""),
    user_id: int | None = Query(default=None, ge=1),
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    comment = _comment_or_404(db, comment_id)
    action = ModerationAction.comment_removed
    measure = Measure(
        action=action,
        reason=parse_reason(action, reason),
        moderator=admin_user,
        user=comment.author,
        details=details,
        target_id=comment.id,
        content=comment.text,
        reporters=comment_reporters(db, comment.id),
    )
    record_and_notify(db, measure, background_tasks)
    db.delete(comment)  # ORM delete cascades the comment's likes, reports and reply subtree
    db.commit()
    _log.info("admin=%s deleted comment id=%s author=%s", admin_user, comment_id, measure.user.username)
    return _back_to_comments(user_id)


@router.post("/comments/{comment_id}/dismiss-reports", include_in_schema=False)
def dismiss_comment_reports(
    comment_id: int,
    background_tasks: BackgroundTasks,
    reason: str = Form(default=""),
    details: str = Form(default=""),
    user_id: int | None = Query(default=None, ge=1),
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    """Keep the comment, clear its reports, and tell each reporter no rule
    was broken (DSA art. 16(5))."""
    comment = _comment_or_404(db, comment_id)
    reporters = comment_reporters(db, comment.id)
    if not reporters:
        raise HTTPException(status_code=404, detail="This comment has no reports")
    action = ModerationAction.comment_report_dismissed
    measure = Measure(
        action=action,
        reason=parse_reason(action, reason),
        moderator=admin_user,
        user=comment.author,
        details=details,
        target_id=comment.id,
        content=comment.text,
        reporters=reporters,
    )
    record_and_notify(db, measure, background_tasks)
    db.query(CommentReport).filter(CommentReport.comment_id == comment.id).delete(synchronize_session=False)
    db.commit()
    _log.info("admin=%s dismissed %d report(s) on comment id=%s", admin_user, len(reporters), comment_id)
    return _back_to_comments(user_id)


@router.get("/bans", response_class=HTMLResponse, include_in_schema=False)
def list_bans(
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    return _render_bans(db.query(BannedIP).all())


@router.post("/bans/{ban_id}/delete", include_in_schema=False)
def unban_ip(
    ban_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    ban = db.get(BannedIP, ban_id)
    if not ban:
        raise HTTPException(status_code=404, detail="Ban not found")
    _security.lift_permaban(ban.ip)
    # The strikes go too: left at the threshold, the next offense would
    # turn straight into another permanent ban.
    db.query(Strike).filter(Strike.ip == ban.ip).delete(synchronize_session=False)
    db.delete(ban)
    db.commit()
    _log.info("admin=%s unbanned ip=%s (was: %s)", admin_user, ban.ip, ban.reason)
    return RedirectResponse(f"{_P}/bans", status_code=303)
