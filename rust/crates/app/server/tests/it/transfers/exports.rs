/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.274032
+ Revised: 	2026/12/28 15:01:07.448573
*/

//! When an export can be asked for and fetched, and how long it stays.

use std::path::PathBuf;
use std::time::Duration;

use renar_api_transfers::{delete_export, purge_expired_exports};
use renar_server::prepare_with;
use renar_test_database::TestSchema;
use serde_json::{Value, json};

use super::whole::exported;
use super::{FULL, PLAIN, ask, server};
use crate::around::nobody;
use crate::held::until_it_waits_for;
use crate::running::{Running, settings};

const ASK: (&str, &str) = ("POST /export/data", "");
const STATUS: (&str, &str) = ("GET /export/data/status", "");
const DOWNLOAD: (&str, &str) = ("GET /export/data/download", "");

/// The folder of a test's server.
pub(super) fn folder(schema: &TestSchema) -> PathBuf {
    std::env::temp_dir().join(schema.name())
}

fn file(server: &Running, user: i32) -> PathBuf {
    let exports = folder(&server.schema).join("media").join("exports");
    exports.join(format!("{user}.7z"))
}

fn state(state: &str) -> (u16, Value) {
    (200, json!({"state": state}))
}

/// Writes the file of an export that was never made.
fn put(server: &Running, user: i32) {
    let file = file(server, user);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("it is made");
    std::fs::write(file, "an export").expect("it is written");
}

#[tokio::test]
async fn an_export_is_made_once_and_the_next_one_waits() {
    let server = server("").await;
    assert_eq!(ask(&server, PLAIN, STATUS).await, state("never_requested"));
    assert_eq!(ask(&server, PLAIN, DOWNLOAD).await.0, 404);
    let (one, other) = tokio::join!(ask(&server, PLAIN, ASK), ask(&server, PLAIN, ASK));
    let mut statuses = [one.0, other.0];
    statuses.sort_unstable();
    assert_eq!(statuses[0], 202, "{one:?} {other:?}");
    assert!(matches!(statuses[1], 409 | 429), "{one:?} {other:?}");
    exported(&server, FULL).await;
    let (status, told) = ask(&server, FULL, ASK).await;
    let told = told["detail"].as_str().expect("why").to_owned();
    assert_eq!(status, 429);
    let begins = "You already have a ready export. You can request a new one in ";
    assert!(
        told.starts_with(begins) && told.ends_with(" UTC)."),
        "{told}"
    );
    // The row alone doesn't make it ready.
    std::fs::remove_file(file(&server, FULL)).expect("it was there");
    assert_eq!(ask(&server, FULL, STATUS).await, state("never_requested"));
    assert_eq!(ask(&server, FULL, DOWNLOAD).await.0, 404);
    exported(&server, FULL).await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_failed_export_says_so_leaves_no_file_and_can_be_asked_for_again() {
    let server = server("").await;
    let exports = file(&server, PLAIN).parent().expect("a folder").to_owned();
    std::fs::create_dir_all(exports.parent().expect("a folder")).expect("it is made");
    std::fs::write(&exports, "in the way").expect("it is written");
    assert_eq!(ask(&server, PLAIN, ASK).await.0, 202);
    let told = loop {
        let (_, told) = ask(&server, PLAIN, STATUS).await;
        if told["state"] == "failed" {
            break told;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let why = "Export failed due to an internal error. Please try again or contact support.";
    assert_eq!(told["error"], why);
    assert_eq!(ask(&server, PLAIN, DOWNLOAD).await.0, 404);
    std::fs::remove_file(&exports).expect("it was there");
    exported(&server, PLAIN).await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_export_lasts_a_week_or_a_day_with_premium() {
    let jobs = "INSERT INTO export_jobs (user_id, queued_at, finished, completed_at, error)
        VALUES (1, now(), true, now() - interval '6 days', NULL),
            (2, now(), true, now() - interval '25 hours', NULL),
            (3, now() - interval '8 days', true, NULL, 'Export failed'),
            (5, now() - interval '2 days', true, NULL, 'Export failed'),
            (6, now() - interval '9 days', false, NULL, NULL);";
    let server = server(jobs).await;
    for user in [1, 2, 3, 5, 6] {
        put(&server, user);
    }
    assert_eq!(ask(&server, PLAIN, STATUS).await, state("ready"));
    assert_eq!(ask(&server, FULL, STATUS).await, state("never_requested"));
    assert_eq!(ask(&server, FULL, DOWNLOAD).await.0, 404);
    let (_, cut_off) = ask(&server, 6, STATUS).await;
    let why = "Export was interrupted by a server restart. Please request it again.";
    assert_eq!(cut_off, json!({"state": "failed", "error": why}));
    let settings = settings(&server.schema, &folder(&server.schema), &[]);
    let app = prepare_with(settings, nobody()).await.expect("it starts");
    assert_eq!(purge_expired_exports(&app).await.expect("purged"), 2);
    assert_eq!(purge_expired_exports(&app).await.expect("purged"), 0);
    let left = [1, 2, 3, 5, 6].map(|user| file(&server, user).exists());
    assert_eq!(left, [true, false, false, true, true]);
    delete_export(&app, PLAIN).await;
    delete_export(&app, PLAIN).await;
    assert!(!file(&server, PLAIN).exists());
    app.database.close().await;
    let schema = server.stop().await;
    let rows = "SELECT user_id::text FROM export_jobs ORDER BY user_id";
    assert_eq!(schema.lines(rows).await, ["1", "5", "6"]);
    schema.remove().await;
}

/// An account that is deleted while its export is made gets none, and none is left behind.
#[tokio::test]
async fn an_export_of_an_account_that_went_leaves_no_file() {
    let server = server("").await;
    // The export has to wait for the lists until the account is gone.
    let mut other = server.schema.stay("BEGIN; LOCK TABLE lists").await;
    assert_eq!(ask(&server, 8, ASK).await.0, 202);
    until_it_waits_for(&server.schema, "lists").await;
    let gone = "DELETE FROM export_jobs WHERE user_id = 8; DELETE FROM users WHERE id = 8; COMMIT";
    assert!(other.tries(gone).await, "the export holds nothing of it");
    // One is made after the other: when this one is there, the first is over.
    exported(&server, PLAIN).await;
    assert!(!file(&server, 8).exists());
    let schema = server.stop().await;
    let row = schema.lines("SELECT user_id::text FROM export_jobs").await;
    assert_eq!(row, ["1"]);
    schema.remove().await;
}

/// Its owner asks for another one while the daily clean-up looks at the old one: it is kept.
#[tokio::test]
async fn an_export_asked_for_again_during_the_clean_up_is_kept() {
    let old = "INSERT INTO export_jobs (user_id, queued_at, finished, completed_at)
        VALUES (1, now() - interval '9 days', true, now() - interval '9 days');";
    let server = server(old).await;
    put(&server, PLAIN);
    let settings = settings(&server.schema, &folder(&server.schema), &[]);
    let app = prepare_with(settings, nobody()).await.expect("it starts");
    let again = "BEGIN; UPDATE export_jobs SET queued_at = now(), finished = false,
        completed_at = NULL";
    let mut other = server.schema.stay(again).await;
    let asked = async {
        until_it_waits_for(&server.schema, "export_jobs").await;
        other.tries("COMMIT").await
    };
    let (purged, is_asked) = tokio::join!(purge_expired_exports(&app), asked);
    assert_eq!((purged.expect("purged"), is_asked), (0, true));
    assert!(file(&server, PLAIN).exists());
    app.database.close().await;
    server.stop().await.remove().await;
}
