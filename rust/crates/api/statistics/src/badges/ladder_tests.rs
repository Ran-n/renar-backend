/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.355254
+ Revised: 	2026/12/29 15:34:00.491645
*/

//! The change from three levels to eleven, on accounts that hold badges of the three: what they
//! have after it, and after the server looked at their whole history once more.

use chrono::Utc;
use renar_platform_database::{Database, History};
use renar_platform_settings::DatabaseLimits;
use renar_test_database::TestSchema;

use super::award::{Reading, Telling, evaluate_at};
use super::shelf::{Order, shelf};

const LIMITS: DatabaseLimits = DatabaseLimits {
    statement_s: 30,
    idle_transaction_s: 30,
    connections: 5,
    connect_s: 30,
};
/// The revision before the ladder.
const BEFORE: &str = "0019_one_code_to_move";

/// Show 1 has 20 episodes, one a day; 1 and 5 saw all of them as they aired, from before origins were
/// kept. Show 2 aired long ago, and 1 tapped 20 of it in 19 hours. The shows from 11 on are over after one
/// episode, a day each: 1 saw ten of them as they aired, 2 one, and 3 three.
const WORLD: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now() FROM generate_series(1, 6) AS n;
    INSERT INTO titles (id, media_type, title, show_status, created_at, updated_at)
    SELECT n, 'tv_show', 'T' || n, CASE WHEN n > 2 THEN 'Ended' ELSE 'Returning Series' END, now(), now()
    FROM generate_series(1, 20) AS n;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT 1, 1, n, date '2024-03-01' + n - 1, now() FROM generate_series(1, 20) AS n UNION ALL
    SELECT 2, 1, n, date '2001-01-01' + n, now() FROM generate_series(1, 30) AS n UNION ALL
    SELECT n, 1, 1, date '2024-06-01' + n, now() FROM generate_series(11, 20) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT u * 100 + t, u, t, 'watching', 0, false, now(), now()
    FROM generate_series(1, 6) AS u, generate_series(1, 20) AS t;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    SELECT u * 100 + 1, 1, n, date '2024-03-01' + n - 1 + time '21:00' FROM unnest(ARRAY[1, 5]) AS u,
        generate_series(1, 20) AS n;
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin, is_initial)
    SELECT 102, 1, n, timestamptz '2024-05-01Z' + n * interval '1 hour', 'marked', true
    FROM generate_series(1, 20) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    SELECT u * 100 + n, 1, 1, date '2024-06-01' + n + time '20:00'
    FROM (VALUES (1, 10), (2, 1), (3, 3)) AS seen (u, many), generate_series(11, 20) AS n
    WHERE n < 11 + many;";
/// As the three levels were given, each with the day of its count.
const HELD: &str = "INSERT INTO user_badges
        (id, user_id, badge_code, title_id, tier, earned_at, seen_at, showcase_position)
    VALUES (1, 1, 'on_air', 1, 1, '2024-03-05T21:00Z', now(), 2),
        (2, 1, 'on_air', 1, 2, '2024-03-10T21:00Z', now(), 1),
        (3, 1, 'on_air', 1, 3, '2024-03-20T21:00Z', now(), NULL),
        (4, 1, 'binge', 2, 1, '2024-05-01T05:00Z', NULL, NULL),
        (5, 1, 'binge', 2, 2, '2024-05-01T10:00Z', now(), NULL),
        (6, 1, 'binge', 2, 3, '2024-05-01T20:00Z', now(), 3),
        (7, 1, 'premiere_night', NULL, 1, '2024-06-12T20:00Z', now(), NULL),
        (8, 1, 'premiere_night', NULL, 2, '2024-06-16T20:00Z', now(), 4),
        (9, 1, 'premiere_night', NULL, 3, '2024-06-21T20:00Z', now(), NULL),
        (10, 1, 'finale', NULL, 1, '2024-06-12T20:00Z', now(), 5),
        (11, 1, 'finale', NULL, 2, '2024-06-16T20:00Z', now(), NULL),
        (12, 1, 'finale', NULL, 3, '2024-06-21T20:00Z', now(), NULL),
        (13, 1, 'daily_streak', NULL, 7, '2024-06-30Z', now(), 6),
        (14, 1, 'year', NULL, 2024, '2025-01-01T12:00Z', now(), NULL),
        (21, 2, 'premiere_night', NULL, 1, '2024-06-12T20:00Z', now(), 1),
        (22, 2, 'finale', NULL, 1, '2024-06-12T20:00Z', now(), NULL),
        (31, 3, 'premiere_night', NULL, 1, '2024-06-12T20:00Z', NULL, 1),
        (32, 3, 'finale', NULL, 1, '2024-06-12T20:00Z', now(), NULL),
        (41, 4, 'on_air', 1, 1, '2024-03-05T21:00Z', now(), 1),
        (51, 5, 'on_air', 1, 1, '2024-03-05T21:00Z', NULL, NULL);
    SELECT setval(pg_get_serial_sequence('user_badges', 'id'), 100);
    INSERT INTO user_streaks (user_id, last_day, run_days, longest)
        SELECT id, '2024-06-30', 1, 7 FROM users WHERE id < 6;
    INSERT INTO badge_evaluations (user_id, evaluated_at, whole_from)
        SELECT id, now(), now() + interval '1 year' FROM users WHERE id < 6;
    DELETE FROM badge_dues;";
/// Without those of the small shows, each on air once.
const BADGES: &str = "SELECT concat_ws(' ', user_id, badge_code, tier,
        to_char(earned_at AT TIME ZONE 'UTC', 'MM-DD HH24'), 'at ' || showcase_position)
    FROM user_badges WHERE badge_code NOT IN ('year', 'daily_streak')
        AND (title_id IS NULL OR title_id < 11)
    ORDER BY user_id, badge_code, title_id, tier";

async fn before() -> (TestSchema, Database) {
    let schema = TestSchema::new().await;
    let database = Database::new(&schema.address(), LIMITS).expect("an address");
    let changes = History::OURS.changes();
    let known = changes.iter().position(|change| change.revision == BEFORE);
    let (known, _) = changes.split_at(known.expect("it is there") + 1);
    database
        .prepare(History::of(known))
        .await
        .expect("an empty schema");
    schema.run(WORLD).await;
    schema.run(HELD).await;
    (schema, database)
}

async fn look(database: &Database, user: i32) {
    let asked = (user, Telling::News, Reading::News);
    evaluate_at(database, asked, Utc::now())
        .await
        .expect("worked out");
}

async fn over((schema, database): (TestSchema, Database)) {
    database.close().await;
    schema.remove().await;
}

#[tokio::test]
async fn what_was_held_is_the_highest_level_its_count_reaches() {
    let (schema, database) = before().await;
    database.migrate(History::OURS).await.expect("the ladder");
    let expected = [
        "1 binge 3 05-01 05",
        "1 binge 4 05-01 10",
        "1 binge 5 05-01 20 at 3",
        "1 finale 3 06-16 20",
        "1 finale 4 06-21 20 at 5",
        "1 on_air 4 03-05 21",
        "1 on_air 5 03-10 21",
        "1 on_air 6 03-20 21 at 1",
        "1 premiere_night 3 06-16 20 at 4",
        // The single ones of 2 are gone; 3 has a second one since the 13th.
        "3 finale 1 06-13 20",
        "3 premiere_night 1 06-13 20 at 1",
        "4 on_air 4 03-05 21 at 1",
        "5 on_air 4 03-05 21",
    ];
    assert_eq!(schema.lines(BADGES).await, expected);
    let others = "SELECT badge_code || ' ' || tier FROM user_badges
        WHERE badge_code IN ('year', 'daily_streak') ORDER BY 1";
    assert_eq!(schema.lines(others).await, ["daily_streak 7", "year 2024"]);
    let due = "SELECT count(*)::text FROM badge_dues WHERE is_quiet AND first_event IS NULL";
    assert_eq!(schema.lines(due).await, ["6"]);
    over((schema, database)).await;
}

/// [`BADGES`] after the whole history was read.
const FILLED: [&str; 30] = [
    "1 binge 1 05-01 02",
    "1 binge 2 05-01 03",
    "1 binge 3 05-01 05",
    "1 binge 4 05-01 08",
    "1 binge 5 05-01 13 at 3",
    "1 finale 1 06-13 20",
    "1 finale 2 06-14 20",
    "1 finale 3 06-16 20",
    "1 finale 4 06-18 20 at 5",
    "1 on_air 1 03-01 21",
    "1 on_air 2 03-02 21",
    "1 on_air 3 03-03 21",
    "1 on_air 4 03-05 21",
    "1 on_air 5 03-08 21",
    "1 on_air 6 03-13 21 at 1",
    // With the premiere of show 1 there are eleven.
    "1 premiere_night 1 06-12 20",
    "1 premiere_night 2 06-13 20",
    "1 premiere_night 3 06-15 20",
    "1 premiere_night 4 06-21 20 at 4",
    "3 finale 1 06-13 20",
    "3 finale 2 06-14 20",
    "3 premiere_night 1 06-13 20",
    "3 premiere_night 2 06-14 20 at 1",
    "4 on_air 4 03-05 21 at 1",
    "5 on_air 1 03-01 21",
    "5 on_air 2 03-02 21",
    "5 on_air 3 03-03 21",
    "5 on_air 4 03-05 21",
    "5 on_air 5 03-08 21",
    "5 on_air 6 03-13 21",
];

/// Every level gets the day of its own count, nothing held is lost and nobody hears of any of it.
#[tokio::test]
async fn the_whole_history_fills_the_ladder_in_silence() {
    let (schema, database) = before().await;
    database.migrate(History::OURS).await.expect("the ladder");
    for user in 1..=6 {
        look(&database, user).await;
    }
    assert_eq!(schema.lines(BADGES).await, FILLED);
    let told = "SELECT body FROM notifications";
    assert!(schema.lines(told).await.is_empty());
    let mut work = database.begin().await.expect("a transaction");
    for user in 1..=6 {
        let shelf = shelf(&mut work, (user, Order::Newest), user).await;
        let shelf = shelf.expect("a shelf");
        assert!(!shelf.iter().any(super::shelf::Mine::is_waiting), "{user}");
    }
    drop(work);
    // All twenty on air: complete, which wasn't told either and never will be.
    let complete = "SELECT concat_ws(' ', user_id, badge_code, tier) FROM user_badges
        WHERE completed_at IS NOT NULL AND title_id < 11 ORDER BY 1";
    assert_eq!(schema.lines(complete).await, ["1 on_air 6", "5 on_air 6"]);
    over((schema, database)).await;
}

/// The change is over, however late somebody comes back: what they tap then is told, and only that.
#[tokio::test]
async fn a_tap_after_the_change_is_news_though_nobody_looked_before() {
    let (schema, database) = before().await;
    database.migrate(History::OURS).await.expect("the ladder");
    let tap = "INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
            VALUES (1, 1, 21, (now() AT TIME ZONE 'UTC')::date, now());
        INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin, is_initial)
            VALUES (501, 1, 21, now(), 'marked', true);";
    schema.run(tap).await;
    look(&database, 5).await;
    let told = "SELECT title || ' / ' || body FROM notifications";
    let expected = ["Badge earned: On air / T1 · Platinum complete"];
    assert_eq!(schema.lines(told).await, expected);
    let unseen = "SELECT concat_ws(' ', badge_code, tier) FROM user_badges
        WHERE user_id = 5 AND seen_at IS NULL ORDER BY tier";
    // The first line waited since before: a level that opens no card.
    assert_eq!(schema.lines(unseen).await, ["on_air 4", "on_air 7"]);
    over((schema, database)).await;
}

/// What an import brings is on the shelf at once and never told; what is tapped after it is.
#[tokio::test]
async fn an_import_fills_the_shelf_without_a_word() {
    let schema = TestSchema::new().await;
    let database = Database::new(&schema.address(), LIMITS).expect("an address");
    database
        .prepare(History::OURS)
        .await
        .expect("an empty schema");
    schema.run(WORLD).await;
    let known = "INSERT INTO user_streaks (user_id, last_day, run_days, longest)
        SELECT id, '2024-06-30', 1, 1 FROM users;";
    schema.run(known).await;
    look(&database, 5).await;
    let earned = "SELECT concat_ws(' ', badge_code, tier) FROM user_badges WHERE user_id = 5
        AND seen_at IS NOT NULL ORDER BY tier";
    let levels: Vec<String> = (1..=6).map(|tier| format!("on_air {tier}")).collect();
    assert_eq!(schema.lines(earned).await, levels);
    assert!(
        schema
            .lines("SELECT body FROM notifications")
            .await
            .is_empty()
    );
    // A file of Renar's own gives nothing.
    let restored = "INSERT INTO episode_watches
            (media_item_id, season, episode, watched_at, date_origin, from_export)
        SELECT 601, season, episode, watched_at, 'imported', true FROM episode_watches
        WHERE media_item_id = 501;";
    schema.run(restored).await;
    look(&database, 6).await;
    let nothing = "SELECT id::text FROM user_badges WHERE user_id = 6";
    assert!(schema.lines(nothing).await.is_empty());
    over((schema, database)).await;
}

/// One show, whose first episodes aired a day each from 1 February on.
async fn with_a_show(episodes: i32) -> (TestSchema, Database) {
    let schema = TestSchema::new().await;
    let database = Database::new(&schema.address(), LIMITS).expect("an address");
    database
        .prepare(History::OURS)
        .await
        .expect("an empty schema");
    let show = format!(
        "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
            VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
        INSERT INTO titles (id, media_type, title, created_at, updated_at)
            VALUES (1, 'tv_show', 'Larkhollow', now(), now());
        INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
            SELECT 1, 1, n, date '2024-01-31' + n, now() FROM generate_series(1, {episodes}) AS n;
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 1, 'watching', 0, false, now(), now());
        INSERT INTO user_streaks (user_id, last_day, run_days, longest) VALUES (1, '2024-01-01', 1, 1);"
    );
    schema.run(&show).await;
    (schema, database)
}

/// The tier, the top and whether it is complete, of the best On air of account 1.
async fn best_on_air(database: &Database) -> serde_json::Value {
    let mut work = database.begin().await.expect("a transaction");
    let shelf = shelf(&mut work, (1, Order::Newest), 1)
        .await
        .expect("a shelf");
    let shelf = serde_json::to_value(&shelf).expect("JSON");
    let shelf = shelf.as_array().expect("a list").iter();
    let on_air: Vec<_> = shelf.filter(|badge| badge["code"] == "on_air").collect();
    let complete = on_air.iter().filter(|badge| badge["is_complete"] == true);
    let best = on_air.iter().max_by_key(|badge| badge["tier"].as_i64());
    let best = best.expect("one");
    assert!(complete.count() <= 1, "only the best can be");
    serde_json::json!([best["tier"], best["top_tier"], best["is_complete"]])
}

/// The examples of the owner. A show of ten episodes tops at Silver (8), one of seven at Bronze (5).
#[tokio::test]
async fn complete_goes_with_the_top_level_of_each_show_and_is_told_once() {
    for (episodes, (top, level), counts) in [
        (10, (5, "Silver"), [8, 9, 10]),
        (7, (4, "Bronze"), [5, 6, 7]),
    ] {
        let (schema, database) = with_a_show(episodes).await;
        let mut seen = 0;
        for count in counts {
            // All in one evaluation, long after the last one aired.
            let taps = format!(
                "INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
                SELECT 1, 1, n, timestamptz '2024-01-31 21:00Z' + n * interval '1 day', 'marked'
                FROM generate_series({seen} + 1, {count}) AS n"
            );
            schema.run(&taps).await;
            seen = count;
            look(&database, 1).await;
            let expected = serde_json::json!([top, top, count == episodes]);
            let best = best_on_air(&database).await;
            assert_eq!(best, expected, "{count} of {episodes}");
        }
        // Taken away and seen again: nothing new.
        for step in [
            "DELETE FROM watch_events WHERE episode = 3",
            "INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
                VALUES (1, 1, 3, '2024-02-03T21:00Z', 'marked')",
        ] {
            schema.run(step).await;
            look(&database, 1).await;
        }
        let told = "SELECT body FROM notifications WHERE title LIKE '%On air' ORDER BY id";
        let plain = format!("Larkhollow · {level}");
        let expected = [plain.clone(), format!("{plain} complete")];
        assert_eq!(schema.lines(told).await, expected);
        over((schema, database)).await;
    }
}
