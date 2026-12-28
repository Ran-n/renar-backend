/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 08:29:07.828360
+ Revised: 	2026/12/28 08:29:07.828360
*/

-- The name that the details of a film or series give it in their language, beside them. A list of a whole library in one
-- language asks for the name of each title, and unpacked all the details of each for it. The column is made from the
-- details by the database itself, so a dump leaves it out and restoring it makes it anew.
ALTER TABLE tmdb_cache ADD COLUMN name text GENERATED ALWAYS AS (
    CASE WHEN kind = 'details' THEN coalesce(nullif(payload ->> 'title', ''), nullif(payload ->> 'name', '')) END
) STORED;
