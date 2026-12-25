#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:52.530491
Revised: 2026/12/26 00:27:26.366882

``uv run renar-backend-sign``: makes and checks the release signatures the
one-click update trusts (minisign's format, see release_signature.py).

    renar-backend-sign keygen <secret-file>          new secret key (hex), prints its public key; never overwrites
    renar-backend-sign public <secret-file>          the public key, in hex and in minisign's form
    renar-backend-sign sign <secret-file> <file>     writes <file>.minisig, signed as this checkout's version
    renar-backend-sign verify <file>                 checks <file>.minisig against the built-in keys
    renar-backend-sign keys                          the built-in keys in minisign's form, signing key first

``<secret-file>`` may be ``-``: the key is then read from standard input (a
decrypted key piped in,
``gpg --batch -q -d …key.gpg | uv run renar-backend-sign sign - …``), so it
never rests in a plain file. ``<file>`` is the release's tarball
(``renar_backend-<version>.tar.gz``) or the Rust server's program
(``renar-server-<version>-linux-x86_64``); one named otherwise, or for another
version than this checkout's, is refused: sign from the release's checkout.
"""

import argparse
import getpass
import os
import secrets
import sys
import tomllib
from pathlib import Path

import blake3

from . import release_signature
from .release_signature import ReleaseKey, SignatureError

_CHUNK = 1 << 16
_SECRET_BYTES = 32
_PACKAGE = "renar_backend"
_PROGRAM = "renar-server"


def parse_secret(text: str) -> bytes:
    """A secret key from its one line of hex."""
    try:
        secret = bytes.fromhex(text.strip())
    except ValueError as exc:
        raise SystemExit("the secret key is not hex") from exc
    if len(secret) != _SECRET_BYTES:
        raise SystemExit(f"the secret key must be {_SECRET_BYTES} bytes, got {len(secret)}")
    return secret


def key_id(public: bytes) -> bytes:
    """minisign key id: the first 8 bytes of the BLAKE3 hash of the public key."""
    return blake3.blake3(public).digest()[: release_signature.KEY_ID_BYTES]


def release_key(public: bytes) -> ReleaseKey:
    return ReleaseKey(public_hex=public.hex(), key_id_hex=key_id(public).hex())


def file_hashes(path: Path) -> tuple[str, bytes]:
    """BLAKE3 (hex) and BLAKE2b-512 (bytes) of a file, in one pass."""
    b3, b2 = blake3.blake3(), release_signature.new_blake2b()
    with path.open("rb") as f:
        while chunk := f.read(_CHUNK):
            b3.update(chunk)
            b2.update(chunk)
    return b3.hexdigest(), b2.digest()


def read_secret(source: str) -> bytes:
    """A secret key (32 bytes, one line of hex) from a file, or from standard input for ``-``."""
    if source == "-":
        text = getpass.getpass("secret key: ") if sys.stdin.isatty() else sys.stdin.read()
    else:
        text = Path(source).read_text(encoding="ascii")
    return parse_secret(text)


# The checkout this module lives in (src/renar_backend/ is two levels down).
CHECKOUT_PYPROJECT = Path(__file__).resolve().parents[2] / "pyproject.toml"


def checkout_version(pyproject: Path | None = None) -> str:
    """The version this checkout declares, read from the checkout the module
    lives in (not the working directory); a clear refusal when there is none."""
    path = pyproject or CHECKOUT_PYPROJECT
    try:
        with path.open("rb") as f:
            return tomllib.load(f)["project"]["version"]
    except OSError as exc:
        raise SystemExit(f"{path} can't be read ({exc}): sign and verify need a renar-backend checkout") from None
    except (tomllib.TOMLDecodeError, KeyError) as exc:
        raise SystemExit(f"{path} has no project version: {exc}") from None


def signed_names(version: str) -> tuple[str, str]:
    """The files of a release that are signed: the tarball and the Rust server's program."""
    return f"{_PACKAGE}-{version}.tar.gz", f"{_PROGRAM}-{version}-linux-x86_64"


def signature_text(secret: bytes, tarball: Path, version: str, *, keys: tuple[ReleaseKey, ...] | None = None) -> str:
    """The ``.minisig`` text for ``tarball`` (or the program), stating ``version`` and its file name."""
    if tarball.name not in (names := signed_names(version)):
        raise SystemExit(f"{tarball.name}: the files of {version} that are signed are named {' and '.join(names)}")
    key = release_key(release_signature.public_key(secret))
    if key not in (release_signature.RELEASE_KEYS if keys is None else keys):
        raise SystemExit("this secret key is not one of the built-in release keys")
    blake3_hex, blake2b = file_hashes(tarball)
    comment = release_signature.trusted_comment(version, tarball.name, blake3_hex)
    return release_signature.sign(secret, key, blake2b, comment=comment)


def verify_asset(tarball: Path, version: str, keys: tuple[ReleaseKey, ...] | None = None) -> None:
    """Both checks the update makes, against the built-in keys; SignatureError when one fails."""
    text = Path(f"{tarball}.minisig").read_text(encoding="utf-8")
    blake3_hex, blake2b = file_hashes(tarball)
    statement = release_signature.Statement(version, tarball.name, blake3_hex)
    sig, key = release_signature.check_statement(text, statement, keys=keys)
    release_signature.check_file(sig, key, blake2b)


def _keygen(path: Path) -> None:
    """Write a new signing key, created with mode 0600 so it is never
    world-readable on POSIX. On Windows that mode only sets the read-only bit:
    the file takes its folder's ACL, so keep the key in a folder only its owner
    can read. An existing file is never overwritten."""
    path.parent.mkdir(parents=True, exist_ok=True)
    secret = secrets.token_bytes(_SECRET_BYTES)
    try:
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        raise SystemExit(f"{path} exists; refusing to overwrite a key") from None
    with os.fdopen(fd, "w", encoding="ascii") as f:
        f.write(secret.hex() + "\n")
    _print_public(secret)


def _print_public(secret: bytes) -> None:
    key = release_key(release_signature.public_key(secret))
    sys.stdout.write(f"public key (hex): {key.public_hex}\n")
    sys.stdout.write(f"key id (hex):     {key.key_id_hex}\n")
    sys.stdout.write(f"minisign form:    {key.minisign_form()}\n")


def _verify(tarballs: list[Path], version: str) -> int:
    failed = 0
    for tarball in tarballs:
        try:
            verify_asset(tarball, version)
            sys.stdout.write(f"{tarball.name}: signed by a release key\n")
        except (SignatureError, OSError) as exc:
            sys.stdout.write(f"{tarball.name}: {exc}\n")
            failed += 1
    return 1 if failed else 0


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="renar-backend-sign", description="Release signatures for the one-click update."
    )
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("keygen").add_argument("secret_file", type=Path)
    commands.add_parser("public").add_argument("secret_file")
    sign = commands.add_parser("sign")
    sign.add_argument("secret_file")
    sign.add_argument("tarballs", nargs="+", type=Path)
    commands.add_parser("verify").add_argument("tarballs", nargs="+", type=Path)
    commands.add_parser("keys")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    if args.command == "keygen":
        _keygen(args.secret_file)
    elif args.command == "public":
        _print_public(read_secret(args.secret_file))
    elif args.command == "sign":
        secret, version = read_secret(args.secret_file), checkout_version()
        for tarball in args.tarballs:
            Path(f"{tarball}.minisig").write_text(signature_text(secret, tarball, version), encoding="utf-8")
            sys.stdout.write(f"signed {tarball.name}\n")
    elif args.command == "verify":
        return _verify(args.tarballs, checkout_version())
    else:
        for key in release_signature.RELEASE_KEYS:
            sys.stdout.write(f"{key.minisign_form()}\n")
    return 0


def cli() -> None:
    raise SystemExit(main())
