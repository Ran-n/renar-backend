/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.440682
+ Revised: 	2026/12/27 18:04:51.936735
*/

//! Updates that go well, and those that fail on the way and are undone.

use renar_platform_database::History;
use renar_platform_updates::{Last, Outcome};
use renar_update::NotBegun;

use crate::bench::{BROKEN, Bench, CHANGES, NEW, OLD, Served, When};

#[tokio::test]
async fn a_good_update_changes_the_database_and_the_program() {
    let bench = Bench::new(CHANGES).await;
    let status = bench.update().await;
    assert_eq!(status.outcome, Outcome::Ok, "{status:?}");
    let versions = (status.from_version.as_str(), status.to_version.as_str());
    assert_eq!(versions, (OLD, NEW));
    assert_eq!(bench.updater.places.updates.last(), Last::Known(status));
    let did = bench.updater.machine.did();
    assert_eq!(did, ["stop", "migrate", "start", "answers"]);
    bench.assert_updated().await;
    assert_eq!(bench.dumps().len(), 1);
    bench.done().await;
}

#[tokio::test]
async fn one_that_leaves_the_database_alone_still_keeps_a_copy_of_it() {
    let bench = Bench::new(&[]).await;
    assert_eq!(bench.update().await.outcome, Outcome::Ok);
    let did = bench.updater.machine.did();
    assert_eq!(did, ["stop", "start", "answers"]);
    bench.assert_updated().await;
    assert_eq!(bench.dumps().len(), 1);
    bench.done().await;
}

#[tokio::test]
async fn a_migration_that_fails_changes_nothing() {
    let bench = Bench::new(BROKEN).await;
    let status = bench.update().await;
    assert_eq!(status.outcome, Outcome::RolledBack);
    assert_eq!(status.failed_step.as_deref(), Some("migrate"));
    let why = status.error.expect("a reason");
    assert!(why.contains("0002_broken"), "{why}");
    bench.assert_as_before(1).await;
    bench.done().await;
}

#[tokio::test]
async fn a_new_version_that_doesnt_answer_is_taken_back_with_its_database() {
    for changes in [CHANGES, &[]] {
        let mut bench = Bench::new(changes).await;
        bench.updater.machine.broken = Some(NEW);
        let status = bench.update().await;
        assert_eq!(status.outcome, Outcome::RolledBack);
        assert_eq!(status.failed_step.as_deref(), Some("verify"));
        bench.assert_as_before(1).await;
        let kept = status.kept.filter(|name| bench.dumps().contains(name));
        assert_eq!(kept.is_some(), !changes.is_empty());
        bench.updater.machine.broken = None;
        assert_eq!(bench.update().await.outcome, Outcome::Ok, "a second try");
        bench.done().await;
    }
}

#[tokio::test]
async fn a_server_that_cant_be_stopped_or_started_ends_as_it_was() {
    for step in ["stop", "start"] {
        let mut bench = Bench::new(CHANGES).await;
        bench.updater.machine.trouble = Some((step, 1, When::Fails));
        let status = bench.update().await;
        assert_eq!(status.outcome, Outcome::RolledBack, "{step}: {status:?}");
        assert_eq!(status.failed_step.as_deref(), Some(step));
        bench.assert_as_before(usize::from(step == "start")).await;
        bench.done().await;
    }
}

#[tokio::test]
async fn going_back_that_fails_is_tried_again_by_whoever_comes_next() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.machine.broken = Some(NEW);
    bench.updater.machine.trouble = Some(("start", 2, When::Fails));
    let status = bench.update().await;
    assert_eq!(status.outcome, Outcome::Failed);
    assert_eq!(status.failed_step.as_deref(), Some("verify"));
    assert!(
        status
            .error
            .expect("both")
            .contains("going back failed at start")
    );
    bench.updater.machine.trouble = None;
    let status = bench.updater.recover().await.expect("it begins");
    let status = status.expect("there is something to finish");
    assert_eq!(status.outcome, Outcome::RolledBack);
    bench.assert_as_before(1).await;
    assert!(matches!(bench.updater.recover().await, Ok(None)));
    bench.done().await;
}

#[tokio::test]
async fn two_at_once_are_one() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.machine.trouble = Some(("stop", 1, When::Before));
    {
        let first = bench.update();
        tokio::pin!(first);
        tokio::select! {
            ended = &mut first => panic!("it ended: {ended:?}"),
            () = bench.updater.machine.waits() => {}
        }
        let before = bench.updater.places.updates.last();
        let second = bench.updater.recover().await;
        assert!(matches!(second, Err(NotBegun::Busy)), "{second:?}");
        let second = bench.update_to(Served::good(NEW)).await;
        assert!(matches!(second, Err(NotBegun::Busy)), "{second:?}");
        assert_eq!(bench.updater.places.updates.last(), before);
    }
    bench.updater.machine.trouble = None;
    let status = bench
        .updater
        .recover()
        .await
        .expect("the first one is gone");
    assert_eq!(status.expect("its rest").outcome, Outcome::RolledBack);
    bench.done().await;
}

/// The updater gives up the new version's data only when it has a copy.
#[tokio::test]
async fn what_the_new_version_left_is_kept_or_nothing_is_put_back() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.machine.broken = Some(NEW);
    bench.die_at("answers", 1, When::Before).await;
    let journal = bench.updater.places.unfinished().expect("readable");
    let dump = journal.expect("a journal").dump.expect("a dump");
    let in_the_way = bench.updater.places.backups().join(format!("{dump}.after"));
    std::fs::create_dir(&in_the_way).expect("a folder where the file would go");
    let status = bench.updater.recover().await.expect("it begins");
    let status = status.expect("there is something to undo");
    assert_eq!(status.outcome, Outcome::Failed);
    let why = status.error.expect("a reason");
    assert!(why.contains("going back failed at keep"), "{why}");
    assert_eq!(bench.revision().await, "0001_test", "it wasn't put back");
    std::fs::remove_dir(&in_the_way).expect("it goes");
    let status = bench.updater.recover().await.expect("it begins");
    let status = status.expect("it is still to be undone");
    assert_eq!(status.outcome, Outcome::RolledBack);
    assert!(status.kept.is_some() && in_the_way.is_file());
    bench.assert_as_before(1).await;
    bench.done().await;
}

/// A killed server's session, or one its role left on purpose, holds what a restore needs.
#[tokio::test]
async fn a_session_left_behind_cant_keep_the_updater_from_going_back() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.machine.broken = Some(NEW);
    let holding = "BEGIN; LOCK TABLE users;
        SELECT pg_advisory_xact_lock(hashtextextended(current_schema()::text, 491328004466))";
    bench.updater.machine.leftover = Some((NEW, holding));
    let status = bench.update().await;
    assert_eq!(status.outcome, Outcome::RolledBack, "{status:?}");
    bench.assert_as_before(1).await;
    bench.done().await;
}

/// The extension that one of them adds isn't in the dump, and is still there when it comes back.
#[tokio::test]
async fn the_changes_of_this_program_are_taken_back_and_made_again() {
    let mut bench = Bench::new(History::OURS.changes()).await;
    bench.updater.machine.broken = Some(NEW);
    let status = bench.update().await;
    assert_eq!(status.failed_step.as_deref(), Some("verify"), "{status:?}");
    bench.assert_as_before(1).await;
    bench.updater.machine.broken = None;
    let status = bench.update().await;
    assert_eq!(status.outcome, Outcome::Ok, "{status:?}");
    bench.done().await;
}
