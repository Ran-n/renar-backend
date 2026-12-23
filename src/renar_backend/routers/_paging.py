#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:26:54.201841
Revised: 2026/12/23 12:59:10.487325

The one way a list endpoint pages: ``limit`` (1 to 500, 60 when omitted) and
``offset``, answered with the page's size in ``X-Page-Size``. A list shorter
than that size is the last page. Every order a page is cut from ends in a
unique column, so two pages never share or skip a row.
"""

from dataclasses import dataclass
from typing import Annotated

from fastapi import Query, Response
from sqlalchemy.orm import Query as OrmQuery

# The page when `limit` is omitted, so an omitted limit never returns a whole list in one response.
DEFAULT_LIST_LIMIT = 60
MAX_LIST_LIMIT = 500
PAGE_SIZE_HEADER = "X-Page-Size"

ListLimit = Annotated[int, Query(ge=1, le=MAX_LIST_LIMIT)]
ListOffset = Annotated[int, Query(ge=0)]


@dataclass(frozen=True)
class ListPage:
    limit: int
    offset: int

    def of[T](self, ordered: OrmQuery[T]) -> OrmQuery[T]:
        """This page of an ordered query."""
        return ordered.offset(self.offset).limit(self.limit)


def list_page(response: Response, limit: ListLimit = DEFAULT_LIST_LIMIT, offset: ListOffset = 0) -> ListPage:
    """The page a list endpoint was asked for (use as a dependency)."""
    response.headers[PAGE_SIZE_HEADER] = str(limit)
    return ListPage(limit, offset)
