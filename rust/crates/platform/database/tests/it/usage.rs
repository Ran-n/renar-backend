/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.236529
+ Revised: 	2026/12/28 00:59:15.638514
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
    let totals = "SELECT path || ' ' || count || ' ' || callers FROM endpoint_totals";
    assert_eq!(schema.lines(totals).await, ["/x/{id} 12 2"]);
    done((schema, database)).await;
}

/// Two servers write for the same accounts and routes while those are deleted: nobody blocks another,
/// and the totals stay the sum of what is kept.
#[tokio::test]
async fn accounts_that_go_while_calls_are_written_block_nobody() {
    let (schema, database) = made().await;
    let people = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
        FROM generate_series(1, 20) AS n";
    schema.run(people).await;
    let now = Utc::now();
    let usage = Usage {
        count: 1,
        last_at: now,
    };
    let calls: BTreeMap<_, _> = (1..=20)
        .flat_map(|user| ["/a", "/b"].map(|path| (user, path)))
        .map(|(user, path)| {
            let call = Calls {
                method: "GET".into(),
                path,
                user_id: Some(user),
                day: now.date_naive(),
            };
            (call, usage)
        })
        .collect();
    let write = async || {
        for _ in 0..20 {
            database.add_usage(&calls).await.expect("written");
        }
    };
    let delete = async {
        for user in (1..=20).rev() {
            let mut work = database.begin().await.expect("a transaction");
            work.remove_account(user).await.expect("it goes");
            work.commit().await.expect("it is kept");
        }
    };
    tokio::join!(write(), write(), delete);
    let kept = "SELECT path || ' ' || sum(count) || ' ' || count(*) FROM endpoint_stats
        GROUP BY path ORDER BY path";
    let totals = "SELECT path || ' ' || count || ' ' || callers FROM endpoint_totals ORDER BY path";
    assert_eq!(schema.lines(totals).await, schema.lines(kept).await);
    done((schema, database)).await;
}
