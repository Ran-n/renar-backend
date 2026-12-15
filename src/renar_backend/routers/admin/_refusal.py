#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:31:06.113867
Revised: 2026/12/10 02:31:06.113867

The panel's side of a refused admin action: an ``ActionRefused`` from a
service function becomes the HTTP error the route always answered with.
"""

from collections.abc import Iterator
from contextlib import contextmanager

from fastapi import HTTPException

from ...refusal import ActionRefused


@contextmanager
def http_refusals() -> Iterator[None]:
    """Turn an ActionRefused raised inside into an HTTPException with its
    status and message."""
    try:
        yield
    except ActionRefused as exc:
        raise HTTPException(status_code=exc.status, detail=exc.detail) from exc
