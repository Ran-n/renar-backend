/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:45:32.385228
+ Revised: 	2026/12/29 23:41:40.225071
*/

//! Leaks as rows: who may open and refuse them, and what follows for statuses, badges and merges.

use std::time::Duration;

use chrono::{TimeDelta, Utc};
use renar_model_library::Cause;
use renar_platform_database::leaks::{Decider, EpisodeKey};
use renar_platform_database::library::{Eyes, Moment};
use renar_platform_database::social::Slice;
use renar_platform_database::{Database, Preferences};
use renar_test_database::TestSchema;

use crate::{done, made};

/// An ended series with two episodes that aired and one, the last, that airs in five days. The first
/// two accounts show leaks. The second and the fourth have seen it all; the others what aired.
const SERIES: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at, shows_leaks)
        SELECT n, 'u' || n, 'u' || n, n || '@example.com', 'x', now(), n < 3 FROM generate_series(1, 4) AS n;
    INSERT INTO titles (id, media_type, title, show_status, imdb_id, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', 'Ended', 'tt0000001', now(), now()),
            (2, 'tv_show', 'Larkhollow again', 'Ended', 'tt0000002', now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT t, 1, e, CASE e WHEN 3 THEN (now() AT TIME ZONE 'UTC')::date + 5 ELSE '2020-01-01' END, now()
        FROM generate_series(1, 2) AS t, generate_series(1, 3) AS e;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        SELECT n, n, 1, 'completed', 3 - n % 2, false, now(), now() FROM generate_series(1, 4) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT n, 1, e, now() FROM generate_series(1, 4) AS n, generate_series(1, 3) AS e
        WHERE e < 3 OR n % 2 = 0;";
const LAST: EpisodeKey = EpisodeKey {
    title_id: 1,
    season: 1,
    number: 3,
};
const STATE: &str =
    "SELECT concat_ws(' ', opened_at IS NOT NULL, refused_at IS NOT NULL, decided_by)
    FROM episode_leaks ORDER BY title_id";

/// The statuses once the title was looked at as after any change of its episodes.
async fn settled((schema, database): (&TestSchema, &Database)) -> Vec<String> {
    while let Some(user) = database.next_undecided(0).await.expect("a look") {
        database.settle_account(user).await.expect("it runs");
    }
    while let Some(title) = database.next_unsettled(0).await.expect("a look") {
        while database.settle_step(title).await.expect("it runs") {}
    }
    let statuses = "SELECT status::text FROM media_items ORDER BY id";
    schema.lines(statuses).await
}

async fn open(database: &Database, by: Decider) -> bool {
    let mut work = database.begin().await.expect("a transaction");
    let is_new = work.open_leak(LAST, (None, by)).await.expect("a look");
    work.commit().await.expect("a commit");
    is_new
}

async fn refuse(database: &Database) -> bool {
    let mut work = database.begin().await.expect("a transaction");
    let by = Decider::Operator(Some(1));
    let is_new = work.refuse_leak(LAST, by).await.expect("a look");
    work.commit().await.expect("a commit");
    is_new
}

#[tokio::test]
async fn a_status_goes_by_what_is_out_for_its_owner() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let both = (&schema, &database);
    let done_with = ["completed"; 4];
    assert_eq!(settled(both).await, done_with);
    assert!(open(&database, Decider::Server).await);
    let one_left = ["watching", "completed", "completed", "completed"];
    assert_eq!(settled(both).await, one_left);
    // Whoever saw it early has nothing left, whatever they or an admin choose later.
    let touch = "UPDATE users SET shows_leaks = false WHERE id = 2;
        INSERT INTO unsettled_titles (title_id, after_entry) VALUES (1, 0) ON CONFLICT DO NOTHING";
    schema.run(touch).await;
    assert_eq!(settled(both).await, one_left);
    assert!(refuse(&database).await);
    assert_eq!(settled(both).await, done_with);
    done((schema, database)).await;
}

#[tokio::test]
async fn the_server_never_overrules_an_admin() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let now = Utc::now();
    let mut work = database.begin().await.expect("a transaction");
    for (at, is_new) in [(now, true), (now - TimeDelta::days(1), false)] {
        assert_eq!(work.suspect_leak(LAST, at).await, Ok(is_new));
    }
    work.commit().await.expect("a commit");
    let first = "SELECT (first_seen_at < now() - interval '1 hour')::text FROM episode_leaks";
    assert_eq!(schema.lines(first).await, ["true"], "the oldest sign");
    assert_eq!(schema.lines(STATE).await, ["f f"]);
    assert!(refuse(&database).await && !refuse(&database).await);
    assert!(!open(&database, Decider::Server).await);
    assert_eq!(schema.lines(STATE).await, ["f t 1"]);
    assert!(open(&database, Decider::Operator(None)).await);
    assert!(!open(&database, Decider::Operator(Some(1))).await);
    assert_eq!(schema.lines(STATE).await, ["t f"]);
    done((schema, database)).await;
}

/// Only what is open, or was, is a change of the title that badges look at.
#[tokio::test]
async fn a_leak_that_only_waits_changes_nothing() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let changed = "SELECT title_id::text FROM title_fact_changes";
    schema.run("DELETE FROM title_fact_changes").await;
    let wait = "INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at)
        VALUES (1, 1, 3, now()); UPDATE episode_leaks SET first_seen_at = now();
        DELETE FROM episode_leaks";
    schema.run(wait).await;
    assert!(schema.lines(changed).await.is_empty());
    let and_open = "INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at)
        VALUES (1, 1, 3, now())";
    schema.run(and_open).await;
    for change in [
        "UPDATE episode_leaks SET opened_at = now()",
        "UPDATE episode_leaks SET refused_at = now()",
        "DELETE FROM episode_leaks",
    ] {
        schema.run("DELETE FROM title_fact_changes").await;
        schema.run(change).await;
        assert_eq!(schema.lines(changed).await, ["1"], "{change}");
    }
    done((schema, database)).await;
}

/// What was decided about a title that turns out to be another one stays with that.
#[tokio::test]
async fn a_leak_follows_its_title_into_another() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    assert!(open(&database, Decider::Operator(Some(1))).await);
    let mut work = database.begin().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("a commit");
    let of = "SELECT title_id::text FROM episode_leaks";
    assert_eq!(schema.lines(of).await, ["2"]);
    assert_eq!(schema.lines(STATE).await, ["t f 1"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn the_account_of_whoever_decided_may_go() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    assert!(open(&database, Decider::Operator(Some(4))).await);
    assert_eq!(schema.lines(STATE).await, ["t f 4"]);
    let gone =
        "DELETE FROM episode_watches; DELETE FROM media_items; DELETE FROM users WHERE id = 4";
    schema.run(gone).await;
    assert_eq!(schema.lines(STATE).await, ["t f"]);
    let gone = "DELETE FROM episodes; DELETE FROM titles WHERE id = 1";
    schema.run(gone).await;
    assert!(schema.lines(STATE).await.is_empty());
    done((schema, database)).await;
}

/// When each entry was last changed, and its status.
const CHANGED: &str = "SELECT concat_ws(' ', updated_at, status) FROM media_items ORDER BY id";

/// Nobody watched anything: an entry isn't put first in the feed of others.
#[tokio::test]
async fn a_leak_dates_no_entry() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let dates = "SELECT DISTINCT updated_at::text FROM media_items";
    schema
        .run("UPDATE media_items SET updated_at = '2026-01-01'")
        .await;
    let before = schema.lines(dates).await;
    let both = (&schema, &database);
    assert!(open(&database, Decider::Server).await);
    assert_eq!(settled(both).await[0], "watching");
    assert_eq!(schema.lines(dates).await, before, "opened");
    assert!(refuse(&database).await);
    assert_eq!(settled(both).await[0], "completed");
    assert_eq!(schema.lines(dates).await, before, "closed");
    // What the catalogue says dates it as ever, also of a series with a leak.
    let more = "UPDATE episodes SET air_date = '2020-01-01' WHERE title_id = 1;
        INSERT INTO unsettled_titles (title_id, after_entry) VALUES (1, 0)";
    schema.run(more).await;
    assert_eq!(settled(both).await[0], "watching");
    assert_eq!(schema.lines(dates).await.len(), 2);
    done((schema, database)).await;
}

/// Turning the setting on or off is as if the leaks were opened or closed for that account.
#[tokio::test]
async fn the_setting_settles_what_its_account_has() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let both = (&schema, &database);
    let other =
        "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at) VALUES (9, 3, 2, 'watching', 0, false, now(), now())";
    schema.run(other).await;
    assert!(open(&database, Decider::Server).await);
    settled(both).await;
    let dates = schema.lines(CHANGED).await;
    for (choice, status) in [(true, "watching"), (false, "completed")] {
        let mut work = database.begin().await.expect("a transaction");
        let chosen = Preferences {
            shows_leaks: Some(choice),
            ..Preferences::default()
        };
        assert_eq!(work.save_preferences(3, &chosen).await, Ok(true));
        assert_eq!(work.save_preferences(3, &chosen).await, Ok(false));
        work.commit().await.expect("a commit");
        let waiting = "SELECT title_id::text FROM unsettled_titles";
        assert!(schema.lines(waiting).await.is_empty(), "nobody else's");
        assert_eq!(settled(both).await[2], status);
    }
    assert_eq!(schema.lines(CHANGED).await, dates);
    done((schema, database)).await;
}

/// Waits until another connection waits for a row that this one holds.
async fn until_blocked(schema: &TestSchema, pid: &str) {
    let waits = format!(
        "SELECT count(*)::text FROM pg_stat_activity WHERE {pid} = ANY(pg_blocking_pids(pid))"
    );
    let waited = async {
        while schema.lines(&waits).await == ["0"] {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(30), waited).await;
    waited.expect("it waits for the row");
}

/// A catalogue that writes a season at the same time holds the rows in one order, and so does a leak.
#[tokio::test]
async fn a_leak_holds_the_rows_in_the_order_of_the_episodes() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    let count = "BEGIN; SET LOCAL lock_timeout = '5s';
        SELECT FROM title_episode_counts WHERE title_id = 1 FOR UPDATE";
    let mut catalogue = schema.stay(count).await;
    let pid = catalogue.lines("SELECT pg_backend_pid()::text").await;
    let opened = async { open(&database, Decider::Server).await };
    let written = async {
        until_blocked(&schema, &pid[0]).await;
        let facts = "INSERT INTO title_fact_changes (title_id, changed_at) VALUES (1, now())
            ON CONFLICT (title_id) DO UPDATE SET changed_at = excluded.changed_at; COMMIT";
        catalogue.run(facts).await;
    };
    let (is_new, ()) = tokio::join!(opened, written);
    assert!(is_new);
    done((schema, database)).await;
}

/// The day of the caller decides: where it is still the day before, it is told as a leak.
#[tokio::test]
async fn it_is_a_leak_until_it_airs_where_the_caller_is() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    assert!(open(&database, Decider::Server).await);
    schema
        .run(
            "UPDATE episodes SET air_date = '2026-05-02' WHERE episode_number = 3;
            UPDATE media_items SET current_season = 1, current_episode = 2 WHERE id = 1",
        )
        .await;
    let day = |day| chrono::NaiveDate::from_ymd_opt(2026, 5, day).expect("a day");
    let mut work = database.begin().await.expect("a transaction");
    for (today, is_leak) in [(day(1), true), (day(2), false)] {
        let entries = work.entries(1, &[1]).await.expect("entries");
        let sheets = work.sheets(entries, (Eyes::Owner, today)).await;
        let sheets = sheets.expect("sheets");
        assert_eq!(sheets[0].position.next_leaked, is_leak);
        let of_season = work.leaks_of_season((1, 1), (1, today)).await;
        assert_eq!(of_season.expect("a list").len(), usize::from(is_leak));
    }
    drop(work);
    done((schema, database)).await;
}

/// Somebody who turns the setting on and off all the time keeps nobody else waiting.
#[tokio::test]
async fn a_choice_leaves_the_pass_over_a_title_where_it_is() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    assert!(open(&database, Decider::Server).await);
    schema
        .run("UPDATE unsettled_titles SET after_entry = 3")
        .await;
    for choice in [true, false, true, false, true] {
        let mut work = database.begin().await.expect("a transaction");
        let chosen = Preferences {
            shows_leaks: Some(choice),
            ..Preferences::default()
        };
        assert_eq!(work.save_preferences(3, &chosen).await, Ok(true));
        work.commit().await.expect("a commit");
    }
    let pass = "SELECT title_id || ' ' || after_entry FROM unsettled_titles";
    assert_eq!(schema.lines(pass).await, ["1 3"]);
    assert_eq!(database.next_undecided(0).await, Ok(Some(3)));
    assert_eq!(database.next_undecided(3).await, Ok(None));
    // Only theirs is looked at: the first account's would be another by now too.
    database.settle_account(3).await.expect("it runs");
    let statuses = "SELECT status::text FROM media_items ORDER BY id";
    let expected = ["completed", "completed", "watching", "completed"];
    assert_eq!(schema.lines(statuses).await, expected);
    assert_eq!(database.next_undecided(0).await, Ok(None));
    done((schema, database)).await;
}

/// Of two leaks of one episode the last decision counts, and one that was decided before one that waits.
#[tokio::test]
async fn the_last_decision_survives_a_merge() {
    let waits = "NULL, NULL, NULL";
    let open = "'2026-01-02', NULL, 1";
    let closed = "'2026-01-02', '2026-01-03', 2";
    let refused = "NULL, '2026-01-01', 3";
    for (gone, kept, stays) in [
        (open, waits, "t f 1"),
        (refused, waits, "f t 3"),
        (waits, open, "t f 1"),
        (open, refused, "t f 1"),
        (refused, open, "t f 1"),
        (closed, open, "t t 2"),
        (open, closed, "t t 2"),
        (waits, waits, "f f"),
    ] {
        let (schema, database) = made().await;
        let leaks = format!(
            "{SERIES} INSERT INTO episode_leaks
                (title_id, season, episode_number, first_seen_at, opened_at, refused_at, decided_by)
            VALUES (1, 1, 3, '2025-12-01', {gone}), (2, 1, 3, '2025-12-02', {kept})"
        );
        schema.run(&leaks).await;
        let mut work = database.begin().await.expect("a transaction");
        work.merge_titles(1, 2).await.expect("they are joined");
        work.commit().await.expect("a commit");
        assert_eq!(schema.lines(STATE).await, [stays], "{gone} into {kept}");
        let first = "SELECT (first_seen_at < '2025-12-02')::text FROM episode_leaks";
        assert_eq!(schema.lines(first).await, ["true"]);
        done((schema, database)).await;
    }
}

/// What the first account's feed says of the second one.
async fn fed(database: &Database) -> Vec<(String, i32)> {
    let mut work = database.begin().await.expect("a transaction");
    let page = Slice {
        limit: 9,
        offset: 0,
    };
    let rows = work.feed(1, page).await.expect("a feed").into_iter();
    rows.map(|row| (row.status, row.episodes_watched)).collect()
}

/// Two titles made one don't tell of an early watch, with a leak or without, listed or not.
#[tokio::test]
async fn a_merge_tells_nobody_of_an_early_watch() {
    let follows = "INSERT INTO follows (follower_id, followed_id, created_at) VALUES (1, 2, now());
        INSERT INTO early_statuses SELECT 2, 'paused', 2, updated_at, updated_at, (SELECT max(id) FROM episode_watches)
            FROM media_items WHERE id = 2;";
    let leak = "INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at)
        VALUES (1, 1, 3, now());";
    let unlisted = "DELETE FROM episodes WHERE title_id = 2 AND episode_number = 3;";
    for more in [String::new(), leak.to_owned(), format!("{leak}{unlisted}")] {
        let (schema, database) = made().await;
        schema.run(&format!("{SERIES}{follows}{more}")).await;
        let before = [("paused".to_owned(), 2)];
        assert_eq!(fed(&database).await, before);
        let mut work = database.begin().await.expect("a transaction");
        work.merge_titles(1, 2).await.expect("they are joined");
        work.commit().await.expect("a commit");
        assert_eq!(fed(&database).await, before, "{more}");
        let own = "SELECT concat_ws(' ', title_id, status, episodes_watched) FROM media_items WHERE id = 2";
        assert_eq!(schema.lines(own).await, ["2 completed 3"]);
        done((schema, database)).await;
    }
}

/// A choice made while the entries are looked at for the one before it has them looked at once more.
#[tokio::test]
async fn a_choice_during_the_look_isnt_lost() {
    let (schema, database) = made().await;
    schema.run(SERIES).await;
    schema
        .run("INSERT INTO unsettled_accounts VALUES (3)")
        .await;
    let look = "BEGIN; SELECT FROM unsettled_accounts WHERE user_id = 3 FOR UPDATE";
    let mut look = schema.stay(look).await;
    let pid = look.lines("SELECT pg_backend_pid()::text").await;
    let chosen = async {
        let mut work = database.begin().await.expect("a transaction");
        let chosen = Preferences {
            shows_leaks: Some(true),
            ..Preferences::default()
        };
        assert_eq!(work.save_preferences(3, &chosen).await, Ok(true));
        work.commit().await.expect("a commit");
    };
    let looked = async {
        until_blocked(&schema, &pid[0]).await;
        look.run("DELETE FROM unsettled_accounts WHERE user_id = 3; COMMIT")
            .await;
    };
    tokio::join!(chosen, looked);
    assert_eq!(database.next_undecided(0).await, Ok(Some(3)));
    done((schema, database)).await;
}

/// Where the day has begun an episode is out, and in UTC it isn't yet: no leak, and nothing for others either.
#[tokio::test]
async fn a_watch_before_the_day_begins_in_utc_dates_nothing_for_others() {
    let (schema, database) = made().await;
    let tomorrow = "UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date + 1 WHERE episode_number = 3;
        UPDATE media_items SET status = 'paused', updated_at = '2026-01-03', created_at = '2025-01-01';
        UPDATE episode_watches SET watched_at = '2026-01-02';
        INSERT INTO follows (follower_id, followed_id, created_at) VALUES (1, 3, now());";
    schema.run(&format!("{SERIES}{tomorrow}")).await;
    let mut work = database.begin().await.expect("a transaction");
    let entry = work.lock_entry(3).await.expect("a look");
    let entry = entry.expect("an entry");
    let today = (Utc::now() + TimeDelta::days(1)).date_naive();
    let moment = Moment::now(None);
    let marked = work.mark_episodes(3, (&[(1, 3)], &moment));
    marked.await.expect("a mark");
    let followed = work.follow_watches(&entry, (Cause::Marking, today));
    followed.await.expect("it follows");
    let page = Slice {
        limit: 9,
        offset: 0,
    };
    let rows = work.feed(1, page).await.expect("a feed");
    assert_eq!(
        (rows[0].status.as_str(), rows[0].episodes_watched),
        ("paused", 2)
    );
    assert_eq!(rows[0].updated_at, entry.updated_at);
    drop(work);
    done((schema, database)).await;
}
