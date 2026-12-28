<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/09 13:30:58.253707
+ Revised: 	2026/12/28 03:01:08.625945
-->

# Docs

[README](../README.md)

- [user-guide.md](user-guide.md) — installing, updating, backing up and
  administering a server, with every server command.
- [development.md](development.md) — setting up, testing and releasing.
- [rust-server.md](rust-server.md) — the Rust server, which took the place of
  the Python one: what it does, how it is laid out and how the two are kept
  the same until the Python one is removed.
- [api.md](api.md) — every endpoint.
- [environment-variables.md](environment-variables.md) — what every `.env`
  setting does, grouped by area (core, external APIs, storage, admin,
  anti-abuse).
- [anti-abuse.md](anti-abuse.md) — how the rate limiting / banning /
  honeypot system in `security.py` works and why it's tuned the way it is.
- [design-decisions.md](design-decisions.md) — why the data model, admin
  panel, caching and other non-obvious architecture choices are the way
  they are.
- [data-safety-audit.md](data-safety-audit.md) — what personal data the
  server keeps, for how long, and which third parties see what.
- [privacy-policy.md](privacy-policy.md) /
  [politica-de-privacidad.es.md](politica-de-privacidad.es.md) and
  [terms-of-service.md](terms-of-service.md) /
  [terminos-del-servicio.es.md](terminos-del-servicio.es.md) — the legal
  texts users accept, in English and Spanish.
