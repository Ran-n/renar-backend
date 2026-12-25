#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.863937
Revised: 2026/12/25 14:03:20.179500

The requests every scenario begins with: an empty server, the scenario's site settings, then its accounts.

They are ordinary steps (dicts, as in a case file) marked `setup`, so the runner sends them like any other and
a server under check is prepared exactly as the recorder's was.
"""

# The names are short on purpose: the leak scan before a commit reads eight characters or more after "password" as a
# real one, and cases/ is full of them.
ACCOUNT_PASSWORD = "contract-Pass-2468"  # of every made-up account of the throwaway server; cases write it {{pw}}
OTHER_PASSWORD = "another-Pass-1357"  # what an account changes it to; {{pw2}}
OVERLONG_PASSWORD = "á" * 37  # 74 bytes, over bcrypt's 72; {{pwx}}
EMAIL_DOMAIN = "example.org"
# Throwaway values the contract server is started with (env.py); a server under check needs the same two.
ADMIN_API_TOKEN = "contract-admin-api-token-0123456789"  # cases write it {{admin_api_token}}
SERVICE_SECRET = "contract-internal-service-secret-0123456789"  # cases write it {{svc}}


def variables(base: str) -> dict[str, object]:
    """The values every scenario knows besides the fixtures: the server's address and the made-up secrets."""
    return {
        "base": base,
        "pw": ACCOUNT_PASSWORD,
        "pw2": OTHER_PASSWORD,
        "pwx": OVERLONG_PASSWORD,
        "admin_api_token": ADMIN_API_TOKEN,
        "svc": SERVICE_SECRET,
    }


def _account_steps(user: dict) -> list[dict]:
    """The requests that make one account: sign up, confirm, then the extras the scenario asks for, sign in."""
    name = user["name"]
    details = {"username": name, "email": f"{name}@{EMAIL_DOMAIN}", "password": ACCOUNT_PASSWORD, "accepts_terms": True}
    steps = [{"call": "POST /auth/register", "json": details, "expect": 201, "save": {f"{name}_id": "id"}}]
    if user.get("confirm", True):
        steps.append({"call": f"POST /_itest/confirm_email/{name}", "expect": 200})
    if user.get("premium"):
        steps.append({"call": f"POST /_itest/set_premium/{name}", "expect": 200})
    if user.get("reviewer"):
        steps.append({"call": f"POST /_itest/whitelist_reviewer/{name}", "expect": 200})
    if user.get("sign_in", True):
        form = {"username": name, "password": ACCOUNT_PASSWORD}
        saved = {f"{name}_token": "access_token"}
        steps.append({"call": "POST /auth/login", "form": form, "expect": 200, "save": saved})
    return steps


def steps(scenario: dict) -> list[dict]:
    """What to send before a scenario's own steps. A user is a name, or `{"name", "premium", "reviewer",
    "confirm", "sign_in"}` (the last two true unless said otherwise)."""
    found = [{"call": "POST /_contract/reset", "expect": 200}]
    if scenario.get("settings"):
        found.append({"call": "POST /_contract/site_settings", "json": scenario["settings"], "expect": 200})
    for user in scenario.get("users", []):
        found += _account_steps({"name": user} if isinstance(user, str) else user)
    return [{**step, "setup": True} for step in found]
