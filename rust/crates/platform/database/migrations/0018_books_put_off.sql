/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 12:21:15.107809
+ Revised: 	2026/12/28 13:19:18.327724
*/

-- When the book catalogue last failed on a book whose edition is looked for, or the edition couldn't be stored. Such a book
-- goes behind the others, so that a few that always fail don't use up every run.
ALTER TABLE unguessed_books ADD COLUMN tried_at timestamp with time zone;

-- The order they are gone through in.
CREATE INDEX ix_unguessed_books_tried_at ON unguessed_books USING btree (tried_at NULLS FIRST, media_item_id);
