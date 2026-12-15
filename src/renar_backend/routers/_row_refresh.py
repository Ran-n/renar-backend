#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 02:37:16.666983
Revised: 2026/12/15 02:37:16.666983

Re-reading a row right after its commit, when a concurrent request may have
deleted it in between.
"""

from fastapi import HTTPException, status
from sqlalchemy import inspect, select
from sqlalchemy.exc import InvalidRequestError
from sqlalchemy.orm import Session


def refresh_or_404(db: Session, row) -> None:
    """db.refresh(row) after a commit. A row a concurrent request deleted in between answers 404, the same answer
    as a row deleted before the request read it. SQLAlchemy 2 raises a plain InvalidRequestError ("Could not
    refresh instance") for that case, not ObjectDeletedError, so the error is told apart by looking the row up:
    any other failure is re-raised."""
    try:
        db.refresh(row)
    except InvalidRequestError:
        if _row_is_stored(db, row):
            raise
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None


def _row_is_stored(db: Session, row) -> bool:
    state = inspect(row)
    if state.identity is None:  # never stored: no concurrent delete to blame
        return True
    primary_key = state.mapper.primary_key
    criteria = [column == value for column, value in zip(primary_key, state.identity, strict=True)]
    return db.execute(select(primary_key[0]).where(*criteria)).first() is not None
