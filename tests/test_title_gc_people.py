#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 21:35:54.495584
Revised: 2026/12/13 21:42:31.427842

The title_gc task (catalog/title_gc.py) beyond tests/test_title_ids.py: a
person a credits answer named is kept for 30 days even when no title links
them, so the person id that answer gave out keeps naming the same person; one
unlinked and unseen for longer, or never marked seen, is deleted. A title
referenced after the selection is kept by the batch's second check.
"""

from datetime import timedelta

from renar_backend.catalog import title_gc
from renar_backend.catalog.title_gc import purge_unreferenced_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Person, Title, TitleRedirect, utcnow
from renar_backend.tmdb.title_people import people_ids


def test_a_person_a_credits_answer_just_named_survives_the_cleanup(client):
    db = SessionLocal()
    try:
        ids = people_ids(db, [{"id": 31, "name": "Ann", "profile_path": "/ann.jpg"}])
        db.commit()
        assert purge_unreferenced_titles(db) == (0, 0)
        assert db.get(Person, ids[31]) is not None
    finally:
        db.close()


def test_naming_a_person_again_marks_them_seen_now(client):
    db = SessionLocal()
    try:
        person_id = people_ids(db, [{"id": 32, "name": "Bo"}])[32]
        db.query(Person).filter(Person.id == person_id).update({"last_seen_at": utcnow() - timedelta(days=40)})
        db.commit()
        assert people_ids(db, [{"id": 32, "name": "Bo"}]) == {32: person_id}
        db.commit()
        assert db.get(Person, person_id).last_seen_at > utcnow() - timedelta(minutes=5)
    finally:
        db.close()


def test_an_unlinked_person_unseen_for_30_days_or_never_seen_is_deleted(client):
    db = SessionLocal()
    try:
        db.add(Person(tmdb_id=33, name="Old", last_seen_at=utcnow() - timedelta(days=31)))
        db.add(Person(tmdb_id=34, name="Never seen"))
        db.commit()
        assert purge_unreferenced_titles(db) == (0, 2)
        assert db.query(Person).count() == 0
    finally:
        db.close()


def test_a_title_referenced_after_the_selection_is_kept_by_its_batch(client):
    db = SessionLocal()
    try:
        long_ago = utcnow() - timedelta(days=40)
        stub = Title(media_type=MediaType.film, tmdb_id=35, title="Stub", created_at=long_ago, last_seen_at=long_ago)
        db.add(stub)
        db.commit()
        stale = title_gc._stale_titles(utcnow())
        selected = list(db.scalars(stale.limit(title_gc.BATCH)))
        db.add(TitleRedirect(old_id=10**6, new_id=stub.id))  # a merge into it lands meanwhile
        db.commit()
        assert title_gc._delete_title_batch(db, stale, selected) == 0
        db.commit()
        assert db.get(Title, stub.id) is not None
    finally:
        db.close()
