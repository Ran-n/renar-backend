/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:21.094729
+ Revised: 	2026/12/28 00:59:21.094729
*/

//! What the server does on its own for those who have a title that changed.

use renar_api_shared::share_out;

use super::bench::Bench;
use crate::around::nobody;

/// ana finished two series that ended. The first can't be written, and she is owed minutes for it.
const ENDED: &str = "INSERT INTO titles (id, media_type, title, runtime_minutes, total_episodes,
            show_status, created_at, updated_at)
        SELECT n, 'tv_show', 'T' || n, 30, 1, 'Ended', now(), now() FROM generate_series(1, 2) n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
            updated_at)
        SELECT n, 1, n, 'watching', 1, false, now(), now() FROM generate_series(1, 2) n;
    CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
        AS $$ BEGIN RAISE EXCEPTION 'not this one'; END; $$;
    CREATE TRIGGER refuse BEFORE UPDATE ON media_items FOR EACH ROW WHEN (new.title_id = 1)
        EXECUTE FUNCTION refuse();
    INSERT INTO unsettled_titles (title_id, after_entry) VALUES (1, 0), (2, 0);
    UPDATE titles SET runtime_minutes = 45 WHERE id = 1;";

#[tokio::test]
async fn one_title_that_fails_keeps_nothing_else_waiting() {
    let bench = Bench::new(nobody(), ENDED).await;
    share_out(&bench.app).await;
    let statuses = "SELECT status::text FROM media_items ORDER BY id";
    bench.has(statuses, &["watching", "completed"]).await;
    let waiting = "SELECT title_id::text FROM unsettled_titles";
    bench.has(waiting, &["1"]).await;
    let minutes = "SELECT total_watch_minutes::text FROM users WHERE id = 1";
    bench.has(minutes, &["75"]).await;
    bench.schema.run("DROP TRIGGER refuse ON media_items").await;
    share_out(&bench.app).await;
    bench.has(statuses, &["completed", "completed"]).await;
    bench.has(waiting, &[]).await;
    bench.end().await;
}
