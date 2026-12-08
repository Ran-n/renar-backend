#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/24 12:36:14.018888
Revised: 2026/12/09 00:20:14.365648

Custom lists: user-made collections of titles, independent of LibraryEntry's
own tracking status. See models.py's List/ListItem docstrings.
"""

import logging

from fastapi import APIRouter, Depends, HTTPException, status
from sqlalchemy import func, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, selectinload

from ..catalog.titles import TitleSpec, find_or_create_title, find_title
from ..database import get_db, is_unique_violation
from ..models import List, ListItem, User
from ..schemas import ListCreate, ListDetailOut, ListItemCreate, ListItemOut, ListItemReorder, ListOut, ListUpdate
from ..schemas.lists import MAX_ITEMS_PER_LIST
from ..users.auth import get_current_user

router = APIRouter(prefix="/lists", tags=["lists"])
_log = logging.getLogger(__name__)
_LIST_ITEM_CONSTRAINT = "uq_list_item"


def _require_target(tmdb_id: int | None, title: str | None) -> None:
    if tmdb_id is None and not title:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Provide tmdb_id or title",
        )


def _item_out(item: ListItem) -> dict:
    t = item.title_ref
    return {
        "id": item.id,
        "title_id": t.id,
        "media_type": t.media_type,
        "tmdb_id": t.tmdb_id,
        "title": t.title,
        "poster_url": t.poster_url,
        "position": item.position,
    }


def _list_out(lst: List, item_count: int | None = None) -> dict:
    return {
        "id": lst.id,
        "name": lst.name,
        "item_count": len(lst.items) if item_count is None else item_count,
        "created_at": lst.created_at,
        "updated_at": lst.updated_at,
    }


def _list_detail(lst: List) -> dict:
    """A list with its items in position order."""
    out = _list_out(lst)
    out["items"] = [_item_out(item) for item in sorted(lst.items, key=lambda i: i.position)]
    return out


def _owned_list_or_404(db: Session, list_id: int, me: User, *, query) -> List:
    lst = query.filter(List.id == list_id).first()
    if lst is None or lst.user_id != me.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return lst


def _get_owned_list(db: Session, list_id: int, me: User) -> List:
    return _owned_list_or_404(db, list_id, me, query=db.query(List))


def _get_owned_list_with_items(db: Session, list_id: int, me: User) -> List:
    query = db.query(List).options(selectinload(List.items).selectinload(ListItem.title_ref))
    return _owned_list_or_404(db, list_id, me, query=query)


def _lock_list_for_add(db: Session, lst: List) -> None:
    """Serialises adds to one list, so the size cap holds under concurrency: the
    row lock lasts to the commit, and the items are read again under it."""
    db.execute(select(List.id).where(List.id == lst.id).with_for_update()).one()
    db.refresh(lst, attribute_names=["items"])


@router.get("", response_model=list[ListOut])
def list_lists(db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    # Counted in SQL: the overview needs how many items, never the items.
    count = select(func.count(ListItem.id)).where(ListItem.list_id == List.id).scalar_subquery()
    rows = db.query(List, count).filter(List.user_id == me.id).order_by(List.created_at.desc(), List.id.desc()).all()
    return [_list_out(lst, item_count=n) for lst, n in rows]


@router.post("", status_code=status.HTTP_201_CREATED, response_model=ListOut)
def create_list(data: ListCreate, db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    lst = List(user_id=me.id, name=data.name)
    db.add(lst)
    db.commit()
    db.refresh(lst)
    return _list_out(lst)


@router.get("/{list_id}", response_model=ListDetailOut)
def get_list(list_id: int, db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    lst = _get_owned_list_with_items(db, list_id, me)
    return _list_detail(lst)


@router.patch("/{list_id}", response_model=ListOut)
def rename_list(list_id: int, data: ListUpdate, db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    lst = _get_owned_list(db, list_id, me)
    lst.name = data.name
    db.commit()
    db.refresh(lst)
    return _list_out(lst)


@router.delete("/{list_id}", status_code=status.HTTP_204_NO_CONTENT)
def delete_list(list_id: int, db: Session = Depends(get_db), me: User = Depends(get_current_user)):
    lst = _get_owned_list(db, list_id, me)
    db.delete(lst)  # ORM delete cascades ListItem rows (cascade="all, delete-orphan")
    db.commit()


@router.post("/{list_id}/items", status_code=status.HTTP_201_CREATED, response_model=ListItemOut)
def add_list_item(
    list_id: int,
    data: ListItemCreate,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    lst = _get_owned_list_with_items(db, list_id, me)
    _lock_list_for_add(db, lst)
    _require_target(data.tmdb_id, data.title)
    if data.tmdb_id is not None and not data.title:
        # a Title row may not exist yet, and one cannot be created nameless
        target = find_title(db, TitleSpec(data.media_type, tmdb_id=data.tmdb_id))
        if target is None:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Provide title for a tmdb_id not seen before",
            )
    else:
        target = find_or_create_title(db, TitleSpec(data.media_type, tmdb_id=data.tmdb_id, title=data.title))
    already = next((item for item in lst.items if item.title_id == target.id), None)
    if already is not None:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Title already in this list")
    if len(lst.items) >= MAX_ITEMS_PER_LIST:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail=f"A list holds at most {MAX_ITEMS_PER_LIST} titles",
        )
    next_position = (max((item.position for item in lst.items), default=-1)) + 1
    item = ListItem(list_id=lst.id, title_id=target.id, position=next_position)
    db.add(item)
    _commit_new_item(db)
    db.refresh(item)
    return _item_out(item)


def _commit_new_item(db: Session) -> None:
    """Commit the new list item. A duplicate on uq_list_item is the title already
    being in the list (409); any other constraint failure is logged and raised."""
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, _LIST_ITEM_CONSTRAINT):
            _log.error("adding a list item failed on a database constraint that is not a duplicate: %s", exc)
            raise
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Title already in this list") from None


@router.delete("/{list_id}/items/{item_id}", status_code=status.HTTP_204_NO_CONTENT)
def remove_list_item(
    list_id: int,
    item_id: int,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    lst = _get_owned_list(db, list_id, me)
    item = db.get(ListItem, item_id)
    if item is None or item.list_id != lst.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    db.delete(item)
    db.commit()


@router.put("/{list_id}/items/reorder", response_model=ListDetailOut)
def reorder_list_items(
    list_id: int,
    data: ListItemReorder,
    db: Session = Depends(get_db),
    me: User = Depends(get_current_user),
):
    lst = _get_owned_list_with_items(db, list_id, me)
    existing_ids = {item.id for item in lst.items}
    if len(data.item_ids) != len(existing_ids) or set(data.item_ids) != existing_ids:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="item_ids must contain every item in this list exactly once",
        )
    items_by_id = {item.id: item for item in lst.items}
    for position, item_id in enumerate(data.item_ids):
        items_by_id[item_id].position = position
    db.commit()
    return _list_detail(lst)
