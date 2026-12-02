#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 18:22:04.783347
Revised: 2026/12/01 10:28:41.837130


The SECRET_KEY rules, in one place: the server refuses to start with a key
that breaks them (main.refuse_a_forgeable_secret_key), and deploy-prod checks
prod's key against the same rules before it changes anything. Kept free of
imports so the deploy tool can use it without loading the app.
"""

MIN_SECRET_KEY_CHARS = 32
PLACEHOLDER_SECRET_KEY_PREFIXES = ("dev-only-", "change-me")
