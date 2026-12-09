"""The row lock every writer of one list's items takes first (the app's add and
the TV Time import), so the size cap holds when two of them run at once."""

from sqlalchemy import select
from sqlalchemy.orm import Session

from .models import List


def lock_list_for_add(db: Session, lst: List) -> None:
    """Serialises adds to one list: the row lock lasts to the commit, and the items
    are read again under it, so the caller's cap check sees every committed add."""
    db.execute(select(List.id).where(List.id == lst.id).with_for_update()).one()
    db.refresh(lst, attribute_names=["items"])
