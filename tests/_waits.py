#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/24 20:21:29.895204
Revised: 2026/12/24 20:21:29.895204

How long a test waits for something that must happen: another thread, a child process, a background job.

Long on purpose. When all is well the wait ends at once, and on a busy PC a short one fails code that works. A wait that
checks something is still blocked is not one of these, and stays short where it is used.
"""

PATIENCE_S = 120
