#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:25:35.312588
Revised: 2026/12/26 03:30:40.173937

Folding a duplicate Title into the one that holds its identity.

Happens when a transient TMDB/TVDB outage let an import create a fresh
unmatched row for a show that's already tracked under a different Title (see
catalog/titles.py's backfill_title_tmdb_id). Without
the merge the two rows stay permanently split, and every caller resolving
the winner never sees the loser's library entries, watches, ratings,
comments, reviews or list items. Also moving one account's things alone from
one title to another (move_own_rows): an import never merges two titles
(catalog/title_claims.py).
"""

import logging

from sqlalchemy import select, text, update
from sqlalchemy.orm import Query, Session, aliased

from ..badge_models import UserBadge
from ..media.image_service import gc_image
from ..models import (
    Comment,
    Episode,
    EpisodeRatingAggregate,
    LibraryEntry,
    List,
    ListItem,
    Review,
    Title,
    TitleRedirect,
    TmdbCache,
)

_log = logging.getLogger(__name__)

# metadata the winner takes from the loser where it has none itself
_GAP_FIELDS = (
    "poster_url",
    "backdrop_url",
    "runtime_minutes",
    "total_episodes",
    "total_seasons",
    "original_language",
    "overview",
    "tagline",
    "imdb_id",
    "wikidata_id",
    "tvdb_id",
    "year",
    "release_date",
    "page_count",
)


def merge_titles(db: Session, *, loser: Title, winner: Title) -> None:
    """Repoint every row that references `loser` onto `winner`, then delete
    `loser`.

    Where that collides with something `winner` already has (the same user's
    LibraryEntry or Review, the same list's item, a synced Episode, a cached
    TmdbCache entry), `winner`'s own copy wins, since it carries the resolved
    identity, and the loser's is dropped rather than reconciled field by
    field. Watch minutes and community ratings follow the moved entries
    through the database triggers (db_triggers.py). The caller must run this
    inside an open transaction or savepoint: the answer folding
    (routers/_catalog_answers.py) calls it inside a begin_nested, and the
    backfills (catalog/titles.py) call it in the branch of an IntegrityError
    that their own savepoint caught.
    """
    if loser.id == winner.id:
        return
    _merge_library_entries(db, db.query(LibraryEntry).filter(LibraryEntry.title_id == loser.id), winner)
    _merge_episode_runtimes(db, loser, winner)
    _merge_dependents(db, loser, winner)
    _merge_metadata(db, loser, winner)
    db.flush()
    _record_redirect(db, loser, winner)
    db.delete(loser)
    db.flush()
    _log.info(
        "merge_titles: merged duplicate title_id=%s (%r) into title_id=%s (%r)",
        loser.id,
        loser.title,
        winner.id,
        winner.title,
    )


def move_own_rows(db: Session, user_id: int, *, source: Title, target: Title) -> None:
    """Move what ``user_id`` alone has on ``source`` to ``target``: their entry, review, badges, list
    items and the threads they started that nobody else wrote in. Both titles stay, with all that is
    other people's. Where ``target`` already has the account's own, that one wins, as in a merge."""
    if source.id == target.id:
        return
    entries = db.query(LibraryEntry).filter(LibraryEntry.title_id == source.id, LibraryEntry.user_id == user_id)
    _merge_library_entries(db, entries, target)
    # the triggers moved the ratings, and an aggregate down to nobody's would keep the title from the cleanup
    db.query(EpisodeRatingAggregate).filter_by(title_id=source.id, rating_count=0).delete()
    reviews = db.query(Review).filter(Review.title_id == source.id, Review.user_id == user_id)
    _merge_rows(db, reviews, target, key=("user_id",))
    own_lists = db.query(List.id).filter(List.user_id == user_id)
    items = db.query(ListItem).filter(ListItem.title_id == source.id, ListItem.list_id.in_(own_lists))
    _merge_rows(db, items, target, key=("list_id",))
    badges = db.query(UserBadge).filter(UserBadge.title_id == source.id, UserBadge.user_id == user_id)
    _merge_rows(db, badges, target, key=("user_id", "badge_code", "tier"))
    roots = {root for (root,) in db.query(Comment.id).filter_by(title_id=source.id, user_id=user_id)}
    db.query(Comment).filter(Comment.id.in_(roots - _roots_others_joined(db, roots))).update({"title_id": target.id})


def _roots_others_joined(db: Session, roots: set[int]) -> set[int]:
    """The ids among ``roots`` with a reply, at any depth, that isn't by the root's author."""
    thread = (
        select(Comment.id.label("root_id"), Comment.user_id.label("starter_id"), Comment.id)
        .where(Comment.id.in_(roots))
        .cte(name="own_threads", recursive=True)
    )
    reply = aliased(Comment)
    thread = thread.union_all(
        select(thread.c.root_id, thread.c.starter_id, reply.id).where(reply.parent_id == thread.c.id)
    )
    joined = select(thread.c.root_id).join(Comment, Comment.id == thread.c.id)
    return set(db.scalars(joined.where(Comment.user_id.is_distinct_from(thread.c.starter_id))))


def _merge_episode_runtimes(db: Session, loser: Title, winner: Title) -> None:
    """An episode both titles have keeps the survivor's runtime, unless the survivor has none."""
    db.execute(
        text(
            "UPDATE episodes AS w SET runtime_minutes = l.runtime_minutes "
            "FROM episodes AS l "
            "WHERE w.title_id = :winner AND l.title_id = :loser "
            "AND w.season = l.season AND w.episode_number = l.episode_number "
            "AND w.runtime_minutes IS NULL AND l.runtime_minutes IS NOT NULL"
        ),
        {"winner": winner.id, "loser": loser.id},
    )


def _merge_dependents(db: Session, loser: Title, winner: Title) -> None:
    """Moves the rows that name the loser: episodes, cached payloads, reviews,
    list items, badges and comments; the loser's rating aggregates are dropped."""
    for model, key in (
        (Episode, ("season", "episode_number")),
        (TmdbCache, ("kind", "season", "language")),
        (Review, ("user_id",)),
        (ListItem, ("list_id",)),
        (UserBadge, ("user_id", "badge_code", "tier")),
    ):
        _merge_rows(db, db.query(model).filter(model.title_id == loser.id), winner, key=key)
    db.query(Comment).filter(Comment.title_id == loser.id).update({"title_id": winner.id})
    # The triggers moved every rating to the winner's aggregates, so the
    # loser's rows are down to zero.
    db.query(EpisodeRatingAggregate).filter(EpisodeRatingAggregate.title_id == loser.id).delete()


def _record_redirect(db: Session, loser: Title, winner: Title) -> None:
    """The loser's id leads to the winner from now on (item 84). Redirects
    that named the loser are repointed first, so every redirect names a live
    title: the chain is flat, and the loser's delete cascades nothing."""
    db.execute(update(TitleRedirect).where(TitleRedirect.new_id == loser.id).values(new_id=winner.id))
    db.add(TitleRedirect(old_id=loser.id, new_id=winner.id))


def _merge_library_entries(db: Session, entries: Query, winner: Title) -> None:
    """Move `entries` to `winner`; one whose user already has an entry there is dropped, with its
    episode watches, and theirs on `winner` stays as it is."""
    movers = entries.with_entities(LibraryEntry.user_id)
    on_winner = db.query(LibraryEntry.user_id).filter(LibraryEntry.title_id == winner.id)
    winner_users = {uid for (uid,) in on_winner.filter(LibraryEntry.user_id.in_(movers))}
    orphaned_images: set[int | None] = set()
    moved = []
    for entry in entries:
        if entry.user_id not in winner_users:
            entry.title_id = winner.id
            moved.append(entry)
            continue
        _log.warning(
            "user_id=%s tracks both title_id=%s and title_id=%s; dropping the duplicate entry",
            entry.user_id,
            entry.title_id,
            winner.id,
        )
        orphaned_images |= {entry.custom_poster_image_id, entry.custom_backdrop_image_id}
        orphaned_images |= {still.still_image_id for still in entry.episode_custom_stills}
        db.delete(entry)
    db.flush()
    for entry in moved:
        db.expire(entry, ["title_ref"])  # loaded before the move, it would still be the old title
    for image_id in orphaned_images:
        gc_image(image_id, db)


def _merge_rows(db: Session, rows: Query, winner: Title, *, key: tuple[str, ...]) -> None:
    """Move `rows`, one model's rows of another title, to `winner`, deleting those
    whose `key` it already has. Deleted through the ORM, so a dropped
    review takes its likes and reports with it. Of `winner`'s own rows only those
    that share the key's first column with `rows` are read: nobody else's."""
    model = rows.column_descriptions[0]["entity"]
    owner = getattr(model, key[0])

    def key_of(row) -> tuple:
        return tuple(getattr(row, name) for name in key)

    on_winner = db.query(model).filter(model.title_id == winner.id, owner.in_(rows.with_entities(owner)))
    taken = {key_of(row) for row in on_winner}
    for row in rows:
        if key_of(row) in taken:
            db.delete(row)
        else:
            row.title_id = winner.id
    db.flush()


# Link tables of item 64: (table, column naming the other side). The winner
# keeps its own links and takes the loser's missing ones, as with genres.
_FACT_LINKS = (
    ("title_companies", "company_id"),
    ("title_networks", "network_id"),
    ("title_countries", "country_code"),
)


def _merge_facts(db: Session, loser: Title, winner: Title) -> None:
    for table, column in _FACT_LINKS:
        db.execute(
            text(
                f"INSERT INTO {table} (title_id, {column}) "
                f"SELECT :winner, {column} FROM {table} WHERE title_id = :loser "
                "ON CONFLICT DO NOTHING"
            ),
            {"winner": winner.id, "loser": loser.id},
        )
        db.execute(text(f"DELETE FROM {table} WHERE title_id = :loser"), {"loser": loser.id})
    # People (item 65) and a book's authors (item 72): the winner keeps its
    # own; it takes the loser's only when it has none.
    params = {"winner": winner.id, "loser": loser.id}
    for table in ("title_people", "title_authors"):
        if not db.execute(text(f"SELECT EXISTS (SELECT 1 FROM {table} WHERE title_id = :winner)"), params).scalar():
            db.execute(text(f"UPDATE {table} SET title_id = :winner WHERE title_id = :loser"), params)
        db.execute(text(f"DELETE FROM {table} WHERE title_id = :loser"), params)
    # the links moved under the ORM's feet: reload them, never delete them twice
    db.expire(loser, ["author_links"])
    db.expire(winner, ["author_links"])
    _merge_adaptations(db, params)
    # A book's editions (item 76) are unique on their own Open Library id, so
    # they all move: the entries' chosen editions stay theirs.
    db.execute(text("UPDATE editions SET title_id = :winner WHERE title_id = :loser"), params)


def _merge_adaptations(db: Session, params: dict) -> None:
    """Book <-> screen links (item 75) move to the winner on either side,
    unless the winner already has that pair or the pair would join the winner
    to itself; what can't move goes with the loser."""
    for side, other in (("source_title_id", "adaptation_title_id"), ("adaptation_title_id", "source_title_id")):
        db.execute(
            text(
                f"UPDATE title_adaptations AS t SET {side} = :winner "
                f"WHERE t.{side} = :loser AND t.{other} <> :winner AND NOT EXISTS ("
                f"SELECT 1 FROM title_adaptations AS u WHERE u.{side} = :winner AND u.{other} = t.{other})"
            ),
            params,
        )
        db.execute(text(f"DELETE FROM title_adaptations WHERE {side} = :loser"), params)


def _merge_metadata(db: Session, loser: Title, winner: Title) -> None:
    # Genres via the ORM relationship, not a raw Core statement on
    # title_genres: `loser` is about to be db.delete()'d, and the ORM
    # independently manages its own secondary-table rows for that delete — a
    # Core-level DELETE here would race it and blow up with StaleDataError
    # when the ORM's cleanup finds nothing left to remove.
    winner_genre_names = {g.name for g in winner.genre_rows}
    winner.genre_rows.extend(g for g in loser.genre_rows if g.name not in winner_genre_names)
    loser.genre_rows = []
    _merge_facts(db, loser, winner)
    for field in _GAP_FIELDS:
        if getattr(winner, field) is None and getattr(loser, field) is not None:
            if field == "tvdb_id":  # unique per media type: the loser lets go before the winner takes it
                value, loser.tvdb_id = loser.tvdb_id, None
                db.flush()
                winner.tvdb_id = value
            else:
                setattr(winner, field, getattr(loser, field))
