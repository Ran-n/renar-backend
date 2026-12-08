#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 19:08:31.852954
Revised: 2026/12/08 19:08:31.852954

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

from functools import cache
from ipaddress import IPv4Network, IPv6Network, ip_address, ip_network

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


@cache
def _trusted() -> tuple[IPv4Network | IPv6Network, ...]:
    return tuple(ip_network(cidr) for cidr in (*CLOUDFLARE_RANGES, *LOOPBACK_RANGES))


def is_trusted_proxy(peer: str) -> bool:
    """Whether the socket peer `peer` is a proxy whose forwarded address counts."""
    try:
        address = ip_address(peer)
    except ValueError:
        return False  # "unknown" or a test client's name: not a proxy
    if address.version == 6 and address.ipv4_mapped is not None:
        address = address.ipv4_mapped
    return any(address in network for network in _trusted())
