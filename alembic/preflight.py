#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:02.958185
Revised: 2026/12/01 10:28:37.677655

Ownership check run before every migration (see env.py).

A migration can only change what the role running it owns: ``CREATE OR
REPLACE FUNCTION``, ``ALTER TABLE`` and ``ALTER TYPE`` fail with "must be
owner of ..." on anything else. Prod's database was moved once with
``pg_restore --no-owner`` and only its tables were handed to ``renar``, so 8
trigger functions and 2 enum types stayed owned by ``postgres`` until a
migration tripped on them (0.25.0). This check finds every such object up
front and stops before the first migration runs, with the statements that
fix it.

Lives next to env.py, not in the app package: the admin panel's update runs
the migration with the new ``alembic/`` but the old ``src/`` still in place,
so env.py may only rely on files in this folder. ``deploy-prod`` reads the
same SQL to check prod before it stops the server.
"""

from sqlalchemy import Connection, text

# Every object in the current schema not owned by {owner} that a migration
# could need to change: tables, sequences, views, functions and enum, domain
# and range types. Objects that belong to an extension (its owner is the
# extension's) and sequences that follow their table's owner are left out.
# {owner} is a bind parameter (":owner") or an SQL expression ("current_user").
FOREIGN_OBJECTS_SQL = """
SELECT o.kind, o.name, o.owner FROM (
    SELECT CASE c.relkind WHEN 'S' THEN 'SEQUENCE' WHEN 'v' THEN 'VIEW'
                          WHEN 'm' THEN 'MATERIALIZED VIEW' ELSE 'TABLE' END AS kind,
           format('%I.%I', n.nspname, c.relname) AS name,
           pg_get_userbyid(c.relowner) AS owner, 'pg_class'::regclass AS cls, c.oid
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p', 'S', 'v', 'm')
      AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass
                      AND d.objid = c.oid AND c.relkind = 'S' AND d.deptype IN ('a', 'i'))
    UNION ALL
    SELECT CASE p.prokind WHEN 'p' THEN 'PROCEDURE' WHEN 'a' THEN 'AGGREGATE' ELSE 'FUNCTION' END,
           format('%I.%I(%s)', n.nspname, p.proname, pg_get_function_identity_arguments(p.oid)),
           pg_get_userbyid(p.proowner), 'pg_proc'::regclass, p.oid
    FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
    WHERE n.nspname = current_schema()
    UNION ALL
    SELECT 'TYPE', format('%I.%I', n.nspname, t.typname),
           pg_get_userbyid(t.typowner), 'pg_type'::regclass, t.oid
    FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
    WHERE n.nspname = current_schema() AND t.typtype IN ('e', 'd', 'r', 'm')
) o
WHERE o.owner <> {owner}
  AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = o.cls AND d.objid = o.oid AND d.deptype = 'e')
ORDER BY o.kind, o.name
"""


class OwnershipError(RuntimeError):
    """Objects the migrating role doesn't own; the message says how to fix it."""


def foreign_objects(conn: Connection, owner: str) -> list[tuple[str, str, str]]:
    """(kind, qualified name, owner) of every object ``owner`` can't migrate."""
    rows = conn.execute(text(FOREIGN_OBJECTS_SQL.format(owner=":owner")), {"owner": owner}).all()
    return [tuple(row) for row in rows]


def fix_statements(objects: list[tuple[str, str, str]], owner: str) -> list[str]:
    return [f'ALTER {kind} {name} OWNER TO "{owner}";' for kind, name, _ in objects]


def check(conn: Connection) -> None:
    """Raise OwnershipError, before anything changes, if the current role
    doesn't own every object a migration may touch."""
    if conn.dialect.name != "postgresql":
        return
    owner = conn.execute(text("SELECT current_user")).scalar_one()
    objects = foreign_objects(conn, owner)
    if objects:
        listing = "\n".join(f"  {kind} {name} (owner {by})" for kind, name, by in objects)
        fixes = "\n".join(f"  {line}" for line in fix_statements(objects, owner))
        raise OwnershipError(
            f"{len(objects)} object(s) aren't owned by {owner!r}, so a migration that changes them "
            f"would fail. Nothing was migrated.\n{listing}\nAs a superuser, run:\n{fixes}"
        )
