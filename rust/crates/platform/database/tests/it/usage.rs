/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.236529
+ Revised: 	2026/12/25 22:37:53.124357
*/

use std::collections::BTreeMap;

use chrono::Utc;
use renar_platform_database::{Calls, Usage};

use crate::{done, made};

const USER: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now())";

#[tokio::test]
async fn calls_add_up_and_those_of_a_deleted_account_are_no_ones() {
    let (schema, database) = made().await;
    schema.run(USER).await;
    let now = Utc::now();
    let call = |user_id| Calls {
        method: "GET".into(),
        path: "/x/{id}",
        user_id,
        day: now.date_naive(),
    };
    let usage = Usage {
        count: 2,
        last_at: now,
    };
    let calls = BTreeMap::from([
        (call(None), usage),
        (call(Some(1)), usage),
        (call(Some(9)), usage),
    ]);
    for _ in 0..2 {
        database.add_usage(&calls).await.expect("written");
    }
    let stats = "SELECT path || ' ' || coalesce(user_id::text, '-') || ' ' || count
        FROM endpoint_stats ORDER BY user_id NULLS FIRST";
    assert_eq!(schema.lines(stats).await, ["/x/{id} - 8", "/x/{id} 1 4"]);
    let days = schema
        .lines("SELECT user_id || ' ' || count FROM request_days")
        .await;
    assert_eq!(days, ["1 4"]);
    done((schema, database)).await;
}
