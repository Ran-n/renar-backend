#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:31:06.085812
Revised: 2026/12/10 02:31:06.085812

An admin action's refusal, shared by the panel and the server's commands.

The service functions behind the admin panel's write routes (users/
account_admin.py, moderation/account_measures.py, invite_codes.py, …) raise
``ActionRefused`` when they won't act. The panel answers it as the HTTP error
it always gave (routers/admin/_refusal.py); a server command prints its
message as one line on stderr and exits 1 (cli_support.py).
"""


class ActionRefused(Exception):
    """The action was refused; the message is the one-line reason and
    ``status`` the HTTP status the panel answers with."""

    def __init__(self, status: int, detail: str) -> None:
        super().__init__(detail)
        self.status = status
        self.detail = detail
