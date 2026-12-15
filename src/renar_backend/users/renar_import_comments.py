#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.410015
Revised: 2026/12/15 12:09:56.940371

The comments part of a Renar-export import (users/export.py's comments.json).
Roots come first, each on its title (a film's or series' shared Title, or a
book's by its Open Library work); then replies go in parent by parent, however
deep their nesting, in one pass over the replies. A reply whose parent is no comment
of this export is dropped, not attached to an unrelated row by id.

Comment depth is tracked so an imported thread stops where a posted one would
(MAX_REPLY_DEPTH): deeper replies would never be shown. Every row with an id
that isn't a number or text (a list, an object, a bool) is dropped and counted,
since the id is the only key a reply can name its parent by.
"""

from collections import Counter, deque
from datetime import UTC, datetime

from sqlalchemy.orm import Session

from ..catalog.titles import TitleSpec
from ..constants import MAX_REPLY_DEPTH
from ..models import Comment, MediaType
from . import renar_import_books, renar_import_refs
from .import_limits import comment_text, episode_number, log_dropped, season_number, title_name
from .import_readers import utc_stamp
from .renar_import_run import ImportRun, screen_title


def _comment_media_type(row: dict) -> MediaType | None:
    """The root comment's media type, None when it is unknown, the episode
    it names isn't one, or its scope doesn't fit its title: the comment would
    land on the wrong thread. As CommentCreate: only a show has seasons and
    episodes, and a season and an episode are given together."""
    for field, check in (("season", season_number), ("episode", episode_number)):
        if row.get(field) is not None and check(row[field]) is None:
            return None
    media_type = renar_import_refs.title_ref(row).media_type
    season, episode = season_number(row.get("season")), episode_number(row.get("episode"))
    if media_type != MediaType.tv_show and (season is not None or episode is not None):
        return None
    if (season is None) != (episode is None):
        return None
    return media_type


def _usable_id(value: object) -> bool:
    """Whether an export id can key a reply to its parent: a number or a text, never a bool."""
    return isinstance(value, str) or (isinstance(value, int) and not isinstance(value, bool))


class _CommentImport:
    """One export's comments into the run's account."""

    def __init__(self, db: Session, run: ImportRun):
        self.db = db
        self.run = run
        self.dropped: Counter[str] = Counter()
        self.new_id: dict[object, int] = {}  # the export's comment id -> this server's
        self.depth: dict[int, int] = {}  # this server's comment id -> its depth (root 0)
        self.too_deep: set[object] = set()  # export ids cut at the depth cap, with their replies
        self.skipped: set[object] = set()  # export ids dropped for their own content, with their replies
        self.done = 0

    def tick(self) -> None:
        self.done += 1
        if self.done % 100 == 0:
            self.run.report(done=self.done)

    def skip(self, reason: str, count: int = 1) -> None:
        self.dropped[reason] += count
        self.run.summary["comments_skipped"] += count

    def _existing(self, *conditions) -> int | None:
        # limit 1: the same text may have been posted twice
        return self.db.query(Comment.id).filter(Comment.user_id == self.run.user_id, *conditions).limit(1).scalar()

    def _created(self, row: dict) -> datetime:
        """The comment's date in UTC; an unreadable one is the import's own time, and counted."""
        when = utc_stamp(row.get("created_at"))
        if when is None:
            self.dropped["comments with an unreadable date, kept with the import time"] += 1
            return datetime.now(UTC)
        return when

    def _add(self, row: dict, depth: int, **fields) -> None:
        comment = Comment(user_id=self.run.user_id, created_at=self._created(row), **fields)
        self.db.add(comment)
        self.db.flush()
        self.keep(row, comment.id, depth)
        self.run.summary["comments"] += 1

    def keep(self, row: dict, comment_id: int, depth: int) -> None:
        self.new_id[row["id"]] = comment_id
        self.depth[comment_id] = depth

    def root(self, row: dict) -> None:
        media_type, text, name = _comment_media_type(row), comment_text(row.get("text")), title_name(row.get("title"))
        if media_type is None or not name or not text:
            self.skip_content(row, "comments without a usable title, text or episode")
            return
        # The same checked path as a library row's title: a file can't plant
        # its own name on a shared catalog title.
        if media_type == MediaType.book:
            # never None: book_title gives up only on a blank name, refused above
            title = renar_import_books.book_title(self.db, row, name, dropped=self.dropped)
        else:
            spec = TitleSpec(media_type, tmdb_id=renar_import_refs.title_ref(row).tmdb_id, title=name)
            title = screen_title(self.db, spec, self.run)
        season, episode = season_number(row.get("season")), episode_number(row.get("episode"))
        same = (Comment.title_id == title.id, Comment.season == season, Comment.episode == episode)
        existing = self._existing(*same, Comment.text == text)
        if existing is not None:
            self.keep(row, existing, 0)
            return
        self._add(row, 0, title_id=title.id, season=season, episode=episode, text=text)

    def reply(self, row: dict, parent_id: int) -> None:
        text = comment_text(row.get("text"))
        depth = self.depth[parent_id] + 1
        if not text:
            self.skip_content(row, "replies without text")
        elif depth >= MAX_REPLY_DEPTH:
            self.cut_too_deep(row)
        elif (existing := self._existing(Comment.parent_id == parent_id, Comment.text == text)) is not None:
            self.keep(row, existing, depth)
        else:
            self._add(row, depth, title_id=None, parent_id=parent_id, season=None, episode=None, text=text)

    def skip_content(self, row: dict, reason: str) -> None:
        """Drop a comment for its own content; its replies are dropped with it."""
        self.skipped.add(row["id"])
        self.skip(reason)

    def cut_too_deep(self, row: dict) -> None:
        self.too_deep.add(row["id"])
        self.skip("replies nested deeper than a thread shows")

    def replies(self, pending: list[dict]) -> list[dict]:
        """Attach every reply to its parent in one pass over the replies: they are grouped by
        parent first, and each reply placed releases its own replies, so a chain of any depth
        costs one step per reply. Returns the replies no parent released: those whose parent
        was never imported, since a parent dropped on purpose drops them with it."""
        waiting: dict[object, list[dict]] = {}
        for row in pending:
            self.tick()
            if _usable_id(row["parent_id"]):
                waiting.setdefault(row["parent_id"], []).append(row)
            else:
                self.skip_content(row, "replies to a comment with an id that isn't a number or text")
        ready = deque(parent for parent in waiting if self._settled(parent))
        while ready:
            for row in waiting.pop(ready.popleft(), []):
                self._place_reply(row)
                ready.append(row["id"])  # placed, cut or dropped: its own replies may go now
        return [row for rows in waiting.values() for row in rows]

    def _settled(self, comment_id: object) -> bool:
        """Whether an export id is placed, cut or dropped, so its replies can be placed or dropped."""
        return comment_id in self.new_id or comment_id in self.too_deep or comment_id in self.skipped

    def _place_reply(self, row: dict) -> None:
        """Place one reply whose parent is settled: under the parent, cut with it, or dropped with it."""
        parent = row["parent_id"]
        if parent in self.too_deep:
            self.cut_too_deep(row)
        elif parent in self.new_id:
            self.reply(row, self.new_id[parent])
        else:
            self.skip_content(row, "replies to a comment that was skipped")


def import_comments(db: Session, rows: list[dict], run: ImportRun) -> None:
    """Add the export's comments to the run's account and commit. No commit
    until every comment is in, so a failed run leaves none of them."""
    run.report(stage="Importing comments", done=0, total=len(rows))
    job = _CommentImport(db, run)
    usable = []
    for row in rows:
        if _usable_id(row.get("id")):
            usable.append(row)
        else:
            job.skip("comments with an id that isn't a number or text")
    for row in usable:
        if row.get("parent_id") is None:
            job.tick()
            job.root(row)
    # What no parent placed replies to a comment outside this export (someone
    # else's): it can't be attached without misrepresenting it.
    if orphans := job.replies([row for row in usable if row.get("parent_id") is not None]):
        job.skip("replies to a comment outside the export", len(orphans))
    log_dropped(run.user_id, "comments", job.dropped)
    db.commit()
