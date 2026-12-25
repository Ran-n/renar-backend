/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.963717
+ Revised: 	2026/12/25 19:45:11.453755
*/

//! What is kept of imports and exports for a server that was started since. The rest of this area's
//! statements is run by the server's tests of whole imports.

use chrono::{TimeDelta, Utc};
use renar_platform_database::transfers::ImportJob;
use serde_json::json;

use crate::{done, made};

const USERS: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT id, 'user' || id, 'user' || id, id || '@example.com', 'x', now()
    FROM generate_series(1, 5) AS id";

fn begun(kind: &str) -> ImportJob {
    ImportJob {
        kind: kind.to_owned(),
        finished: false,
        error: None,
        summary: None,
    }
}

fn ended(kind: &str) -> ImportJob {
    ImportJob {
        finished: true,
        summary: Some(json!({"shows": 1})),
        ..begun(kind)
    }
}

#[tokio::test]
async fn an_account_has_one_import_of_each_kind_and_is_told_of_the_last() {
    let (schema, database) = made().await;
    schema.run(USERS).await;
    let mut work = database.begin().await.expect("a transaction");
    assert_eq!(work.last_import(1).await.expect("a look"), None);
    let jobs = [begun("renar"), ended("tvtime"), ended("renar")];
    for job in &jobs {
        work.save_import_job(1, job).await.expect("saved");
        let last = work.last_import(1).await.expect("a look");
        assert_eq!(last.as_ref(), Some(job));
    }
    assert_eq!(work.last_import(2).await.expect("a look"), None);
    work.commit().await.expect("a commit");
    let kept = "SELECT kind || ' ' || finished FROM import_jobs ORDER BY kind";
    assert_eq!(schema.lines(kept).await, ["renar true", "tvtime true"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn an_export_that_failed_is_over_a_while_after_it_was_asked_for() {
    let (schema, database) = made().await;
    schema.run(USERS).await;
    let jobs = "INSERT INTO export_jobs (user_id, queued_at, finished, completed_at, error)
        VALUES (1, now() - interval '9 days', true, now() - interval '3 days', NULL),
            (2, now() - interval '9 days', true, now(), NULL),
            (3, now() - interval '9 days', true, NULL, 'no room'),
            (4, now(), true, NULL, 'no room'),
            (5, now() - interval '9 days', false, NULL, NULL)";
    schema.run(jobs).await;
    let mut work = database.begin().await.expect("a transaction");
    let yesterday = Utc::now() - TimeDelta::days(1);
    let ended = work.exports_ended_before(yesterday).await.expect("a look");
    assert_eq!(
        ended,
        [1, 3],
        "one that never ended was cut off by a restart"
    );
    let is_waited_for = work.finish_export_job(5, None).await.expect("ended");
    work.delete_export_job(1).await.expect("deleted");
    let gone = work.finish_export_job(1, None).await.expect("a look");
    assert_eq!((is_waited_for, gone), (true, false));
    drop(work);
    done((schema, database)).await;
}
