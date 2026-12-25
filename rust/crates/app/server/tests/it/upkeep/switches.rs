/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.555319
+ Revised: 	2026/12/25 18:42:36.555319
*/

//! Whether a task runs, and what is written down of it.

use super::bench::Bench;
use crate::around::nobody;

#[tokio::test]
async fn a_task_that_is_off_does_nothing() {
    let off = "INSERT INTO periodic_task_runs (task_key, enabled) VALUES ('title_gc', false);
        INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Old', now() - interval '40 days', now());";
    let bench = Bench::new(nobody(), off).await;
    assert_eq!(bench.turn("title_gc").await, "");
    bench.has("SELECT title FROM titles", &["Old"]).await;
    bench
        .schema
        .run("UPDATE periodic_task_runs SET enabled = true")
        .await;
    let turn = bench.turn("title_gc").await;
    assert_eq!(turn, "ok: 1 titles and 0 people deleted");
    bench.has("SELECT title FROM titles", &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_failure_is_written_down_without_its_reason() {
    let bench = Bench::new(nobody(), "ALTER TABLE export_jobs RENAME TO lost;").await;
    let turn = bench.turn("export_cleanup").await;
    assert_eq!(turn, "error: cleanup failed, see server logs");
    bench
        .schema
        .run("ALTER TABLE lost RENAME TO export_jobs")
        .await;
    assert_eq!(bench.turn("export_cleanup").await, "ok: 0 exports purged");
    let times = "SELECT (last_started_at <= last_finished_at)::text FROM periodic_task_runs";
    bench.has(times, &["true"]).await;
    bench.end().await;
}
