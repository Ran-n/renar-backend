/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.745511
+ Revised: 	2026/12/27 23:59:23.748726
*/

//! The feed and the profiles.

use renar_platform_database::social::Slice;
use renar_test_database::TestSchema;

use crate::{done, made};

/// Account 1 follows 2 to 5, of whom 4 is suspended and 5 blocked them. Titles 1 to 3 are films of
/// 100 minutes, and an entry's number says whose it is and of which title.
const FOLLOWED: &str = "INSERT INTO users (id, username, username_key, email, password_hash,
        created_at, banned)
    SELECT n, 'user' || n, 'user' || n, n || '@example.com', 'x', now(), n = 4
    FROM generate_series(1, 5) n;
    INSERT INTO follows (follower_id, followed_id, created_at)
    SELECT 1, n, now() FROM generate_series(2, 5) n;
    INSERT INTO user_blocks (blocker_id, blocked_id, created_at) VALUES (5, 1, now());
    INSERT INTO titles (id, media_type, title, title_key, runtime_minutes, created_at, updated_at)
    SELECT n, 'film', 'Film ' || n, 'film ' || n, 100, now(), now() FROM generate_series(1, 3) n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at)
    SELECT person * 10 + film, person, film, 'completed', 0, false, now(),
        date '2026-01-01' + CASE WHEN film = 3 THEN 9 ELSE person * film END
    FROM generate_series(1, 5) person, generate_series(1, 3) film;";

async fn followed() -> TestSchema {
    let (schema, database) = made().await;
    schema.run(FOLLOWED).await;
    database.close().await;
    schema
}

#[tokio::test]
async fn the_feed_is_the_newest_of_everyone_shown_page_by_page() {
    let schema = followed().await;
    let database = crate::open(&schema);
    let mut work = database.begin().await.expect("a transaction");
    // Both third films were changed on one day: the newer entry is first.
    let expected = [33, 23, 32, 22, 31, 21];
    for limit in [1, 2, 4, 100] {
        let mut told = Vec::new();
        for offset in (0..8).step_by(usize::try_from(limit).expect("a size")) {
            let page = work.feed(1, Slice { limit, offset }).await;
            told.extend(page.expect("a page").iter().map(|row| row.id));
        }
        assert_eq!(told, expected, "{limit} at a time");
    }
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn the_furthest_page_of_the_feed_is_empty() {
    let schema = followed().await;
    let database = crate::open(&schema);
    let mut work = database.begin().await.expect("a transaction");
    let last = Slice {
        limit: 500,
        offset: i64::MAX,
    };
    assert!(work.feed(1, last).await.expect("a page").is_empty());
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_profile_tells_the_minutes_that_are_stored() {
    let schema = followed().await;
    let database = crate::open(&schema);
    let mut work = database.begin().await.expect("a transaction");
    let profiles = work.profiles(1, &[3, 2]).await.expect("profiles");
    let told: Vec<_> = profiles
        .iter()
        .map(|one| (one.author.id, one.total_watch_minutes, one.items))
        .collect();
    assert_eq!(told, [(3, 300, 3), (2, 300, 3)]);
    drop(work);
    done((schema, database)).await;
}

/// Whoever renames an account again and again doesn't keep every name from others.
#[tokio::test]
async fn an_account_holds_its_last_five_names() {
    let schema = followed().await;
    let database = crate::open(&schema);
    let mut work = database.begin().await.expect("a transaction");
    for name in ["a", "b", "c", "d", "e", "f", "b"] {
        let renamed = work.rename(1, (name, name)).await;
        renamed.expect("a new name");
    }
    let since = chrono::Utc::now() - chrono::TimeDelta::days(1);
    let mut held = Vec::new();
    for name in ["user1", "a", "b", "c", "d", "e", "f"] {
        let mut cooling = async |by| work.name_is_cooling((name, by), since).await;
        assert!(
            !cooling(Some(1)).await.expect("an answer"),
            "its own {name}"
        );
        if cooling(Some(2)).await.expect("an answer") {
            held.push(name);
        }
    }
    assert_eq!(held, ["a", "c", "d", "e", "f"]);
    drop(work);
    done((schema, database)).await;
}
