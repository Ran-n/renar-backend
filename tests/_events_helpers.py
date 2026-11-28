#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:25:35.440116
Revised: 2026/11/25 09:46:50.337444

Stand-in event loop for tests that read events.py's queues without running
one: the callback publish() hands to the loop runs at once, in the caller.
"""


class InlineLoop:
    def call_soon_threadsafe(self, callback, *args) -> None:
        callback(*args)
