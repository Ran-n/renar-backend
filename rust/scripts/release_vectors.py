#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 00:24:18.416502
Revised: 2026/12/26 00:24:18.416502

A release signature made by the tool that signs releases, with a made-up key: the Rust server must understand it.
Part of vectors.py.
"""

import blake3

_SEED = bytes([7]) * 32
_CONTENT = b"an invented program"
_FILE, _VERSION = "renar-server-1.2.3-linux-x86_64", "1.2.3"


def signature() -> dict[str, str]:
    from renar_backend import release_sign, release_signature

    key = release_sign.release_key(release_signature.public_key(_SEED))
    blake2b = release_signature.new_blake2b()
    blake2b.update(_CONTENT)
    blake3_hex = blake3.blake3(_CONTENT).hexdigest()
    comment = release_signature.trusted_comment(_VERSION, _FILE, blake3_hex)
    return {
        "public_key": key.minisign_form(),
        "version": _VERSION,
        "file": _FILE,
        "blake3": blake3_hex,
        "blake2b": blake2b.hexdigest(),
        "minisig": release_signature.sign(_SEED, key, blake2b.digest(), comment=comment),
    }
