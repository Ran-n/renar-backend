/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 23:32:35.235896
+ Revised: 	2026/12/27 23:32:35.235896
*/

-- The name an account had before it got another is kept from others for as long as that of a deleted account, or whoever took
-- it at once would pass for its owner. Its owner may have it back at any moment, so the line says whose it was. That of a
-- deleted account says nothing: nobody is left to have it back.
ALTER TABLE released_usernames ADD COLUMN user_id integer,
    ADD CONSTRAINT released_usernames_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL;

CREATE INDEX ix_released_usernames_user_id ON released_usernames USING btree (user_id);
