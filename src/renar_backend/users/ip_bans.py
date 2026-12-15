#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:34:05.371021
Revised: 2026/12/15 08:03:30.788724

Lifting the bans on one IP address: the permanent ban (in this process's
memory and in the database) and the strikes that lead to one. The admin
panel's Banned IPs page (routers/admin/moderation.py) and the
``admin-unban`` command (admin_cli.py) both call ``lift``.

The running server keeps its own copy of the permanent bans in memory
(security.py): a command run in another process lifts only the database
row, so the server needs a restart to forget the ban.
"""

from sqlalchemy.orm import Session

from ..models import BannedIP, Strike
from . import security


def lift(db: Session, ip: str) -> tuple[int, int]:
    """Lift the stored bans on ``ip``: its permanent ban, here and in the
    database, and its strike records; returns (permanent bans, strike records)
    removed. A temporary ban this process holds in memory stays until it
    expires or the server restarts. The strikes go too: left at the threshold, the next offense
    would turn straight into another permanent ban."""
    security.lift_permaban(ip)
    permabans = db.query(BannedIP).filter(BannedIP.ip == ip).delete(synchronize_session=False)
    strikes = db.query(Strike).filter(Strike.ip == ip).delete(synchronize_session=False)
    db.commit()
    return permabans, strikes
