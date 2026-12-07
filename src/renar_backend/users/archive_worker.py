#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 13:46:37.906449
Revised: 2026/12/07 15:39:12.733115

Reads an uploaded 7z in a process of its own (see archive_reader.py, the only
caller), so that what a hostile archive does to py7zr costs no more than the
limits this process starts with. Started by path in isolated mode: nothing of
renar_backend is imported here.

    archive_worker.py <limits as JSON> holds|read <file name>...

The archive comes on stdin. `holds` only answers with its exit code; `read`
writes the named files to stdout, as a stored zip.
"""

import io
import json
import sys
import zipfile
from typing import BinaryIO

import py7zr
from py7zr import archiveinfo
from py7zr.io import BytesIOFactory

try:
    import resource
except ImportError:  # Windows: development machines only, the caller's timeout still holds
    resource = None

EXIT_OK = 0
EXIT_UNREADABLE = 3
EXIT_TOO_LARGE = 4
EXIT_REPEATED = 5
EXIT_MISSING = 6

_PIECE_BYTES = 1024 * 1024


class _RefusedError(Exception):
    def __init__(self, exit_code: int) -> None:
        super().__init__(exit_code)
        self.exit_code = exit_code


def restrict(limits: dict[str, int]) -> None:
    """What this process may use from here on."""
    archiveinfo.MAX_NUMFILES = limits["entries"]
    archiveinfo.MAX_HEADER_SIZE = limits["header_bytes"]
    if resource is not None:
        _limit(resource.RLIMIT_AS, limits["memory_bytes"])
        _limit(resource.RLIMIT_CPU, limits["seconds"])


def _limit(what: int, most: int) -> None:
    allowed = resource.getrlimit(what)[1]  # a hard limit can't be raised
    if allowed != resource.RLIM_INFINITY:
        most = min(most, allowed)
    resource.setrlimit(what, (most, most))


def _check(entries: list, wanted: list[str], limits: dict[str, int]) -> None:
    names = [entry.filename for entry in entries]
    if len(set(names)) < len(names):
        raise _RefusedError(EXIT_REPEATED)
    # py7zr works a size out by subtraction: a negative one hides another
    if any(entry.uncompressed < 0 for entry in entries):
        raise _RefusedError(EXIT_UNREADABLE)
    unpacked = sum(entry.uncompressed for entry in entries)
    read = sum(entry.uncompressed for entry in entries if entry.filename in wanted)
    if unpacked > limits["unpacked_bytes"] or read > limits["read_bytes"]:
        raise _RefusedError(EXIT_TOO_LARGE)


class _Stream:
    """`out` with nothing but writing: zipfile then writes in one pass, as for
    a pipe (a Windows pipe claims it can seek, which zipfile would then do)."""

    def __init__(self, out: BinaryIO) -> None:
        self._out = out

    def write(self, data: bytes) -> int:
        return self._out.write(data)

    def flush(self) -> None:
        self._out.flush()


def _read(archive: py7zr.SevenZipFile, wanted: list[str], limits: dict[str, int], *, out: BinaryIO) -> None:
    _check(archive.list(), wanted, limits)
    factory = BytesIOFactory(limits["read_bytes"])
    archive.extract(targets=wanted, factory=factory)
    # written straight out, a piece at a time: memory is the limit that counts here
    with zipfile.ZipFile(_Stream(out), "w") as members:
        for name, product in factory.products.items():
            _write_member(members, name, product)


def _write_member(members: zipfile.ZipFile, name: str, product: BinaryIO) -> None:
    product.seek(0)
    with members.open(name, "w") as member:
        while piece := product.read(_PIECE_BYTES):
            member.write(piece)


def run(argv: list[str], data: bytes, out: BinaryIO) -> int:
    limits, command, wanted = json.loads(argv[0]), argv[1], argv[2:]
    with py7zr.SevenZipFile(io.BytesIO(data)) as archive:
        if command == "holds":
            return EXIT_OK if set(wanted) <= set(archive.getnames()) else EXIT_MISSING
        _read(archive, wanted, limits, out=out)
    return EXIT_OK


def main(argv: list[str], archive: BinaryIO, out: BinaryIO) -> int:
    """`run`, every failure as an exit code the caller knows."""
    try:
        return run(argv, archive.read(), out)
    except _RefusedError as exc:
        return exc.exit_code
    except MemoryError:
        return EXIT_TOO_LARGE
    except Exception as exc:
        # py7zr raises whatever its parser trips on (TypeError, EOFError,
        # LZMAError, ...) for a damaged or hostile archive
        sys.stderr.write(f"{type(exc).__name__}: {exc}\n")
        return EXIT_UNREADABLE


if __name__ == "__main__":
    restrict(json.loads(sys.argv[1]))
    sys.exit(main(sys.argv[1:], sys.stdin.buffer, sys.stdout.buffer))
