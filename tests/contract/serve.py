#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.818606
Revised: 2026/12/25 13:56:21.818606

Serves today's server on 127.0.0.1 for the contract: the recorder talks to it over HTTP exactly as the checker does,
so both see the same transport.

    uv run python tests/contract/serve.py --port 8011                      a server for check.py, until Ctrl+C
    uv run python tests/contract/serve.py --port 8012 --profile guarded    the same with the abuse guard on

The app's start-up does not run (as in tests/conftest.py), so no periodic task changes the data while cases run.
"""

import argparse
import logging
import signal
import sys
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager

import cases
import env

_log = logging.getLogger("contract.serve")
HOST = "127.0.0.1"
_START_TIMEOUT_S = 60


class _Settled:
    """Holds back the end of each answer until its background work (an e-mail, a statement) is over.

    The server answers first and works after, so the next request could arrive in between and see either state.
    Only the moment the answer ends changes, never what it says.
    """

    def __init__(self, app) -> None:
        self.app = app

    async def __call__(self, scope, receive, send) -> None:
        held: list[dict] = []

        async def hold_the_end(message: dict) -> None:
            if message["type"] == "http.response.body" and not message.get("more_body", False):
                held.append(message)
            else:
                await send(message)

        try:
            await self.app(scope, receive, hold_the_end)
        finally:
            for message in held:
                await send(message)


def _server(app, port: int):
    import uvicorn

    config = uvicorn.Config(_Settled(app), host=HOST, port=port, lifespan="off", log_level="warning")
    return uvicorn.Server(config)


@contextmanager
def running(app) -> Iterator[str]:
    """Serve `app` on a free port of this PC from a thread; gives its address and stops it at the end."""
    server = _server(app, 0)
    thread = threading.Thread(target=server.run, name="contract-server", daemon=True)
    thread.start()
    deadline = time.monotonic() + _START_TIMEOUT_S
    while not server.started:
        if not thread.is_alive() or time.monotonic() > deadline:
            raise RuntimeError("the contract server did not start; its log says why")
        time.sleep(0.05)
    try:
        yield f"http://{HOST}:{server.servers[0].sockets[0].getsockname()[1]}"
    finally:
        server.should_exit = True
        thread.join()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--profile", choices=env.PROFILES, default="main")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    try:
        app = env.boot(args.profile)
    except (cases.BadCase, env.NotThrowaway) as exc:
        _log.error("not started: %s", exc)
        sys.exit(2)
    # As _test_server.py: uvicorn hands CTRL_BREAK back after its shutdown, and Windows' own handler would end the
    # process before the schema is dropped.
    if hasattr(signal, "SIGBREAK"):
        signal.signal(signal.SIGBREAK, lambda *_: sys.exit(0))
    _log.info("answering on http://%s:%d", HOST, args.port)
    _server(app, args.port).run()


if __name__ == "__main__":
    main()
