#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 22:17:33.625937
Revised: 2026/12/15 18:39:38.851451

The parameters SQLAlchemy binds stay out of its error text (database.py
hide_parameters), and a constraint failure is logged by its name only
(constraint_failure), because Postgres' DETAIL line quotes the refused value.
"""

import pytest
from sqlalchemy import text
from sqlalchemy.exc import DBAPIError, IntegrityError

from renar_backend.database import SessionLocal, constraint_failure, error_summary
from renar_backend.models import BannedIP


def test_a_database_error_names_no_bound_value(client):
    with SessionLocal() as db, pytest.raises(DBAPIError) as caught:
        db.execute(text("SELECT :hidden_value, 1 / 0"), {"hidden_value": "s3cret-value"})
    assert "s3cret-value" not in str(caught.value) and "parameters hidden" in str(caught.value)


def test_a_constraint_failure_is_logged_by_name_without_the_refused_value(client):
    with SessionLocal() as db:
        db.add(BannedIP(ip="203.0.113.77"))
        db.commit()
        db.add(BannedIP(ip="203.0.113.77"))
        with pytest.raises(IntegrityError) as caught:
            db.commit()
        db.rollback()
        db.query(BannedIP).delete()
        db.commit()
    assert "203.0.113.77" in str(caught.value)  # Postgres' DETAIL line quotes it
    line = constraint_failure(caught.value)
    assert line == "sqlstate 23505, constraint ix_banned_ips_ip" and "203.0.113.77" not in line


def test_a_database_error_is_logged_by_its_code_and_first_line_only(client):
    with SessionLocal() as db:
        db.add(BannedIP(ip="203.0.113.78"))
        db.commit()
        db.add(BannedIP(ip="203.0.113.78"))
        with pytest.raises(IntegrityError) as caught:
            db.commit()
        db.rollback()
        db.query(BannedIP).delete()
        db.commit()
    line = error_summary(caught.value)
    assert line.startswith("sqlstate 23505: ") and "203.0.113.78" not in line  # the DETAIL line names it
