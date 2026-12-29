/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 13:24:35.524706
+ Revised: 	2026/12/29 15:34:01.968183
*/

//! What someone saw of a show when it aired counts, wherever they wrote it down, and nobody is told.

use std::time::Duration;

use renar_fake_service::FakeService;
use serde_json::json;

use super::tv_time::{answer, beside, episodes, series, tv_time};
use super::{PLAIN, import};

/// A show whose episodes and days Renar knows already. Its owner has it for later.
const DARK: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', 555, 'Dark', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 1, 1, n, date '2020-01-01' + n, now() FROM generate_series(1, 4) AS n;
    INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 'want_to_watch', 0, false, now(), now());";

#[tokio::test]
async fn what_another_service_says_was_seen_on_air_is_on_the_shelf_without_a_word() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, DARK).await;
    let file = tv_time(&[
        series(&["100,Dark,0"]),
        episodes(&[
            "100,1,1,2020-01-02 20:00:00",
            "100,1,2,2020-01-04 20:00:00",
            "100,1,3,2020-01-09 20:00:00",
            "100,1,4,",
        ]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["episodes"], json!(4), "{done}");
    // Badges are worked out after the import has ended.
    let due = "SELECT user_id::text FROM badge_dues";
    for _ in 0..500 {
        if server.schema.lines(due).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let schema = server.stop().await;
    // The third was seen too late and the fourth has no date; a binge needs taps.
    let earned = "SELECT concat_ws(' ', badge_code, tier, (earned_at AT TIME ZONE 'UTC')::date,
        seen_at IS NOT NULL) FROM user_badges ORDER BY tier";
    let expected = ["on_air 1 2020-01-02 t", "on_air 2 2020-01-04 t"];
    assert_eq!(schema.lines(earned).await, expected);
    let told = "SELECT title FROM notifications WHERE kind = 'badge_earned'";
    assert!(schema.lines(told).await.is_empty());
    schema.remove().await;
}
