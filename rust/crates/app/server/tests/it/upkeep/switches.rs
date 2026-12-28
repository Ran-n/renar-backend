/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.555319
+ Revised: 	2026/12/28 06:30:07.874222
*/

//! Whether a task runs, and what is written down of it.

use futures_util::FutureExt;
use renar_api_shared::load_chosen_tasks;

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
    let told =
        "ok: 1 titles and 0 people deleted, 0 pictures that hung nowhere and 0 files without one";
    assert_eq!(turn, told);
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
    let told = "ok: 0 exports purged, 0 files without one deleted";
    assert_eq!(bench.turn("export_cleanup").await, told);
    let times = "SELECT (last_started_at <= last_finished_at)::text FROM periodic_task_runs";
    bench.has(times, &["true"]).await;
    bench.end().await;
}

/// Whoever does a task is woken by what an operator chose, and by nothing else.
#[tokio::test]
async fn a_task_hears_of_another_choice() {
    let bench = Bench::new(nobody(), "").await;
    let mut chosen = bench.app.chosen_task("title_gc");
    assert!(!chosen.now().enabled, "nobody knows yet");
    let look = async || {
        let read = load_chosen_tasks(&bench.app).await;
        read.expect("it is read");
    };
    look().await;
    chosen.change().await;
    assert!(chosen.now().enabled);
    let run = "INSERT INTO periodic_task_runs (task_key, last_status) VALUES ('title_gc', 'ok')";
    bench.schema.run(run).await;
    look().await;
    chosen.change().await;
    assert_eq!(chosen.now().interval_minutes, None);
    bench
        .schema
        .run("UPDATE periodic_task_runs SET last_status = 'error'")
        .await;
    look().await;
    assert!(
        chosen.change().now_or_never().is_none(),
        "nothing was chosen"
    );
    let less = "UPDATE periodic_task_runs SET interval_minutes = 7, enabled = false";
    bench.schema.run(less).await;
    look().await;
    chosen.change().await;
    let now = chosen.now();
    assert_eq!((now.enabled, now.interval_minutes), (false, Some(7)));
    bench
        .schema
        .run("ALTER TABLE periodic_task_runs RENAME TO lost")
        .await;
    assert!(load_chosen_tasks(&bench.app).await.is_err());
    assert_eq!(chosen.now(), now, "the last answer stays");
    bench.end().await;
}
