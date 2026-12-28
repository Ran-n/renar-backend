/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:21.094729
+ Revised: 	2026/12/28 05:07:04.020587
*/

//! What the server does on its own for those who have a title that changed.

use renar_api_shared::{recount_some, share_out};

use super::bench::Bench;
use crate::around::nobody;
use crate::held::until_one_waits_for;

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

/// All four totals are wrong, and that of the second account can't be written.
const WRONG: &str = "UPDATE users SET total_watch_minutes = 9 WHERE id < 5;
    DELETE FROM users WHERE id > 4;
    CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
        AS $$ BEGIN RAISE EXCEPTION 'not this one'; END; $$;
    CREATE TRIGGER refuse BEFORE UPDATE ON users FOR EACH ROW WHEN (new.id = 2)
        EXECUTE FUNCTION refuse();";

#[tokio::test]
async fn an_account_that_cant_be_counted_is_passed() {
    let bench = Bench::new(nobody(), WRONG).await;
    let mut after = Some(0);
    recount_some(&bench.app, &mut after)
        .await
        .expect("it goes on");
    assert_eq!(after, Some(4), "none is counted twice");
    let minutes = "SELECT total_watch_minutes::text FROM users ORDER BY id";
    bench.has(minutes, &["0", "9", "0", "0"]).await;
    recount_some(&bench.app, &mut after).await.expect("it ends");
    assert_eq!(after, None);
    bench.end().await;
}

#[tokio::test]
async fn an_account_noted_for_a_count_that_fails_stays_noted_and_keeps_no_other_waiting() {
    let bench = Bench::new(nobody(), WRONG).await;
    let note = "INSERT INTO accounts_to_recount (user_id) VALUES (2), (3)";
    bench.schema.run(note).await;
    share_out(&bench.app).await;
    let minutes = "SELECT total_watch_minutes::text FROM users ORDER BY id";
    bench.has(minutes, &["9", "9", "0", "9"]).await;
    let noted = "SELECT user_id::text FROM accounts_to_recount";
    bench.has(noted, &["2"]).await;
    bench.end().await;
}

#[tokio::test]
async fn while_the_database_is_away_no_account_is_passed() {
    let bench = Bench::new(nobody(), WRONG).await;
    let hold = "BEGIN; SELECT FROM users WHERE id = 3 FOR UPDATE";
    let holding = bench.schema.stay(hold).await;
    let mut after = Some(2);
    // It goes away while the third account is waited for.
    let (counted, ()) = tokio::join!(recount_some(&bench.app, &mut after), async {
        until_one_waits_for(&bench.schema, "'users'::regclass").await;
        bench.app.database.close().await;
    });
    assert!(counted.is_err());
    assert_eq!(after, Some(2));
    assert!(recount_some(&bench.app, &mut after).await.is_err());
    assert_eq!(after, Some(2), "nor while it can't be asked who is next");
    drop(holding);
    bench.end().await;
}
