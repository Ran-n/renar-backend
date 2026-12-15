#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 19:08:31.852954
Revised: 2026/12/15 02:34:03.408979

The peers whose X-Forwarded-For is believed (users/security.py client_ip):
Cloudflare's proxies, and loopback (a reverse proxy or a Cloudflare Tunnel
on the same machine). Anyone else connecting straight to the origin, such as
an old client on the legacy :8882 port, gets its socket address, whatever
header it sends: otherwise it could claim an exempt address and skip every
limit, or put a victim's address on the ban list.

Cloudflare's ranges are copied from https://www.cloudflare.com/ips-v4 and
https://www.cloudflare.com/ips-v6 ("the definitive source of Cloudflare's
current IP ranges"), fetched 2026-12-08; the page was last updated
2023-09-28. Check it again when Cloudflare announces a change.
"""

import logging
import threading
from functools import cache
from ipaddress import IPv4Address, IPv4Network, IPv6Address, IPv6Network, ip_address, ip_network

_log = logging.getLogger(__name__)

CLOUDFLARE_RANGES = (
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "2400:cb00::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2405:b500::/32",
    "2405:8100::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
)
LOOPBACK_RANGES = ("127.0.0.0/8", "::1/128")

# The longest textual IP address (an IPv6 one with an IPv4 tail and a zone id)
# is far shorter; anything longer is not an address and is never parsed.
_MAX_FORWARDED_TOKEN_LENGTH = 64
# Peers already warned about. Bounded so that a flood from many addresses
# can't grow it; past the bound, further peers are not warned about.
_WARNED_PEERS_LIMIT = 256
_warned_peers: set[str] = set()
_warned_peers_lock = threading.Lock()


@cache
def _trusted() -> tuple[IPv4Network | IPv6Network, ...]:
    return tuple(ip_network(cidr) for cidr in (*CLOUDFLARE_RANGES, *LOOPBACK_RANGES))


def _peer_address(peer: str) -> IPv4Address | IPv6Address | None:
    """The socket peer as an address, an IPv4-mapped IPv6 one unwrapped; None
    for "unknown" or a test client's name."""
    try:
        address = ip_address(peer)
    except ValueError:
        return None
    if address.version == 6 and address.ipv4_mapped is not None:
        return address.ipv4_mapped
    return address


def is_trusted_proxy(peer: str) -> bool:
    """Whether the socket peer `peer` is a proxy whose forwarded address counts."""
    address = _peer_address(peer)
    return address is not None and any(address in network for network in _trusted())


def is_loopback(peer: str) -> bool:
    """Whether the socket peer `peer` is this machine (IPv4-mapped forms included)."""
    address = _peer_address(peer)
    return address is not None and address.is_loopback


def parse_forwarded_client(forwarded: str) -> str | None:
    """The client address a trusted proxy appended to X-Forwarded-For: its
    rightmost entry, in the canonical form bans and exempt addresses are
    stored and compared in, or None when that entry isn't an IP address
    (garbage, an empty entry, a value too long to be one)."""
    token = forwarded.rsplit(",", 1)[-1].strip()
    if not token or len(token) > _MAX_FORWARDED_TOKEN_LENGTH:
        return None
    try:
        return str(ip_address(token))
    except ValueError:
        return None


def note_untrusted_forwarding(peer: str) -> None:
    """Warn once per peer that sent X-Forwarded-For without being a trusted proxy:
    either a client reaching the origin directly (ignored on purpose), or a
    Cloudflare edge range this list doesn't know yet, which would make every
    visitor behind it look like the same address. Peers that aren't IP addresses
    ("unknown", a test client's name) are not real sockets and are not warned about."""
    try:
        ip_address(peer)
    except ValueError:
        return
    with _warned_peers_lock:
        if peer in _warned_peers or len(_warned_peers) >= _WARNED_PEERS_LIMIT:
            return
        _warned_peers.add(peer)
    _log.warning(
        "X-Forwarded-For from %s ignored: it is not a trusted proxy. If %s is a Cloudflare edge, "
        "users/proxy_networks.py may need the current ranges from https://www.cloudflare.com/ips-v4 "
        "and https://www.cloudflare.com/ips-v6",
        peer,
        peer,
    )
