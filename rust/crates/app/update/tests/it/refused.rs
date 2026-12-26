/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.411689
+ Revised: 	2026/12/26 01:58:45.252216
*/

//! Releases that aren't installed. The server never notices.

use renar_outside_forges::program_name;
use renar_platform_updates::{Outcome, Status};
use renar_test_release::{forged_signature, statement};
use renar_update::Account;

use crate::bench::{Bench, CHANGES, NEW, OLD, Served};

/// Nothing was touched, and the panel is told where it ended.
async fn refused(bench: &Bench, status: &Status, step: &str) {
    assert_eq!(status.outcome, Outcome::Refused, "{status:?}");
    assert_eq!(status.failed_step.as_deref(), Some(step), "{status:?}");
    assert_eq!(bench.updater.machine.did(), Vec::<String>::new());
    bench.assert_as_before(0).await;
}

#[tokio::test]
async fn one_that_isnt_signed_as_it_should_or_isnt_what_was_signed() {
    let bench = Bench::new(CHANGES).await;
    let good = Served::good(NEW);
    let says = statement(NEW, &program_name(NEW), &good.program);
    let forged = Served {
        signature: forged_signature(&says, &good.program),
        ..good.clone()
    };
    let swapped = Served {
        program: b"another program".to_vec(),
        ..good.clone()
    };
    // Signed well, as an older version: a hole that was closed must not come back.
    let older = Served {
        version: NEW,
        ..Served::good("0.9.0")
    };
    for (served, why) in [(forged, "key"), (swapped, "BLAKE3"), (older, "no sum")] {
        let status = bench.update_to(served).await.expect("it begins");
        refused(&bench, &status, "download").await;
        assert!(status.error.expect("a reason").contains(why));
    }
    bench.done().await;
}

#[tokio::test]
async fn one_that_isnt_newer() {
    let bench = Bench::new(CHANGES).await;
    for version in [OLD, "0.9.9"] {
        let status = bench.update_to(Served::good(version)).await;
        assert_eq!(status.expect("it begins").outcome, Outcome::Current);
        assert_eq!(bench.updater.machine.did(), Vec::<String>::new());
    }
    let status = bench.update_to(Served::good("newest")).await;
    refused(&bench, &status.expect("it begins"), "check").await;
    let status = bench.no_forge().await;
    refused(&bench, &status, "check").await;
    bench.done().await;
}

#[tokio::test]
async fn one_whose_program_says_it_is_another_version() {
    let bench = Bench::new(CHANGES).await;
    let name = program_name(NEW);
    let program = b"1.0.5".to_vec();
    let served = Served {
        sum: renar_test_release::sum_file(&name, &program),
        signature: renar_test_release::signature(&statement(NEW, &name, &program), &program),
        program,
        version: NEW,
    };
    let status = bench.update_to(served).await.expect("it begins");
    refused(&bench, &status, "program").await;
    bench.done().await;
}

#[tokio::test]
async fn one_without_room_on_the_disk() {
    let mut bench = Bench::new(CHANGES).await;
    for free in [1000, 65_000_000] {
        bench.updater.machine.free = free;
        let status = bench.update().await;
        refused(&bench, &status, "space").await;
        assert!(status.error.expect("a reason").contains("MB free"));
    }
    bench.done().await;
}

/// Room for one dump isn't enough: going back writes another.
#[tokio::test]
async fn one_without_room_for_what_is_written_since() {
    let mut bench = Bench::new(CHANGES).await;
    let size = bench
        .updater
        .postgres
        .database
        .size()
        .await
        .expect("a size");
    bench.updater.machine.free = size * 7 / 2 + 64_000_000;
    let status = bench.update().await;
    refused(&bench, &status, "space").await;
    bench.done().await;
}

/// The new version would be looked for at the same place, and taken back whatever it does.
#[tokio::test]
async fn one_for_a_server_that_is_somewhere_else() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.machine.is_elsewhere = true;
    let status = bench.update().await;
    refused(&bench, &status, "server").await;
    bench.done().await;
}

#[tokio::test]
async fn one_whose_programs_of_the_database_have_no_account() {
    let mut bench = Bench::new(CHANGES).await;
    bench.updater.postgres.account = Account::Named("no-such-account".to_owned());
    let status = bench.update().await;
    refused(&bench, &status, "backup").await;
    bench.done().await;
}

#[tokio::test]
async fn one_for_a_database_it_doesnt_know() {
    let bench = Bench::new(CHANGES).await;
    let stamp = |revision: &str| format!("UPDATE alembic_version SET version_num = '{revision}'");
    let schema = &bench.updater.machine.schema;
    schema.run(&stamp("unknown")).await;
    let status = bench.update().await;
    schema.run(&stamp(renar_platform_database::BASELINE)).await;
    refused(&bench, &status, "database").await;
    bench.done().await;
}
