#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 08:02:28.528392
Revised: 2026/12/15 08:02:28.528392

The row lock every writer of one list's items takes first (the app's add and
the TV Time import), so the size cap holds when two of them run at once."""

from sqlalchemy import select
from sqlalchemy.orm import Session

from .models import List


def lock_list_for_add(db: Session, lst: List) -> bool:
    """Serialises adds to one list: the row lock lasts to the commit, and the items
    are read again under it, so the caller's cap check sees every committed add.
    False when the list was deleted since the caller read it (nothing is locked)."""
    if db.execute(select(List.id).where(List.id == lst.id).with_for_update()).first() is None:
        return False
    db.refresh(lst, attribute_names=["items"])
    return True
