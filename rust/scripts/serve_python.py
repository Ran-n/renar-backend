#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:46:52.427479
Revised: 2026/12/25 14:35:56.908872

Today's Python server on 127.0.0.1, for contract.py: ``serve_python.py <port>``, every setting from the environment.

The book catalog and Wikidata answer fixed data, and TMDB and TheTVDB have no key, so nothing leaves this computer.
"""

import sys

import uvicorn

from renar_backend import _test_upstreams


def main() -> None:
    # Before the app is imported: its modules bind the HTTP clients by name when they load.
    _test_upstreams.install()
    from renar_backend.main import asgi_app

    # The options of renar_backend.__main__ that change an answer.
    uvicorn.run(asgi_app, host="127.0.0.1", port=int(sys.argv[1]), server_header=False, timeout_graceful_shutdown=5)


if __name__ == "__main__":
    main()
