/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.654112
+ Revised: 	2026/12/27 21:29:42.654112
*/

-- A finished series whose seasons the catalogue didn't tell in time: its owner has the answer already, and the episodes that
-- come after it are marked later, also by a server that was started again meanwhile. The line goes when they are, or when
-- the owner says something else of the entry.
CREATE TABLE late_seasons (
    media_item_id integer NOT NULL,
    -- The episodes known then have lower numbers: they were marked with the answer, or taken off by the owner since.
    after_episode integer NOT NULL,
    watched_at timestamp with time zone NOT NULL,
    utc_offset_minutes smallint,
    next_try timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT late_seasons_pkey PRIMARY KEY (media_item_id),
    CONSTRAINT late_seasons_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id) ON DELETE CASCADE
);

CREATE INDEX ix_late_seasons_next_try ON late_seasons USING btree (next_try);
