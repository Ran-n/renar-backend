/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.327368
+ Revised: 	2026/12/26 03:14:42.193187
*/

//! The updater dies, as when the power goes or it is killed, and another one comes after it.

use renar_platform_updates::{Outcome, Phase};

use crate::bench::{Bench, CHANGES, NEW, OLD, When};

/// How the next one ends what the first left.
async fn after(bench: &Bench) -> Outcome {
    let status = bench.updater.recover().await.expect("it begins");
    status.expect("there is something to finish").outcome
}

#[tokio::test]
async fn before_the_new_program_is_in_place_it_is_undone() {
    let steps = [
        ("stop", When::Before, 0),
        ("stop", When::After, 1),
        ("migrate", When::Before, 1),
        ("migrate", When::After, 1),
    ];
    for (step, when, writes) in steps {
        let mut bench = Bench::new(CHANGES).await;
        bench.die_at(step, 1, when).await;
        assert_eq!(after(&bench).await, Outcome::RolledBack, "{step} {when:?}");
        bench.assert_as_before(writes).await;
        assert_eq!(bench.update().await.outcome, Outcome::Ok, "a second try");
        bench.done().await;
    }
}

#[tokio::test]
async fn once_it_is_in_place_only_the_check_is_missing() {
    let steps = [
        ("start", When::Before),
        ("start", When::After),
        ("answers", When::Before),
        ("answers", When::After),
    ];
    for changes in [CHANGES, &[]] {
        for (step, when) in steps {
            let mut bench = Bench::new(changes).await;
            bench.die_at(step, 1, when).await;
            assert_eq!(after(&bench).await, Outcome::Ok, "{step} {when:?}");
            bench.assert_updated().await;
            bench.done().await;
        }
    }
}

#[tokio::test]
async fn going_back_can_be_cut_off_too() {
    let steps = [
        ("stop", When::After),
        ("start", When::Before),
        ("start", When::After),
        ("answers", When::Before),
    ];
    for (step, when) in steps {
        let mut bench = Bench::new(CHANGES).await;
        bench.updater.machine.broken = Some(NEW);
        bench.die_at(step, 2, when).await;
        assert_eq!(after(&bench).await, Outcome::RolledBack, "{step} {when:?}");
        bench.assert_as_before(1).await;
        bench.done().await;
    }
}

#[tokio::test]
async fn the_next_update_first_ends_the_last_one() {
    let mut bench = Bench::new(CHANGES).await;
    bench.die_at("migrate", 1, When::After).await;
    assert_eq!(bench.update().await.outcome, Outcome::RolledBack);
    bench.assert_as_before(1).await;
    let updates = &bench.updater.places.updates;
    assert_eq!(updates.phase(&updates.last()), Phase::Idle);
    assert_eq!(bench.update().await.outcome, Outcome::Ok);
    bench.done().await;
}

#[tokio::test]
async fn a_program_put_there_by_hand_since_is_left_alone() {
    let mut bench = Bench::new(CHANGES).await;
    bench.die_at("migrate", 1, When::Before).await;
    std::fs::write(&bench.updater.places.program, "by hand").expect("written");
    assert_eq!(after(&bench).await, Outcome::Failed);
    assert_eq!(bench.updater.machine.installed(), "by hand");
    bench.done().await;
}

/// Only a schema that is held is a reason to take the server away.
#[tokio::test]
async fn a_database_that_fails_in_another_way_doesnt_cost_the_server() {
    let mut bench = Bench::new(CHANGES).await;
    bench.die_at("stop", 1, When::Before).await;
    let machine = &bench.updater.machine;
    machine.did();
    let rename = "ALTER TABLE alembic_version RENAME version_num TO";
    machine.schema.run(&format!("{rename} other")).await;
    assert_eq!(after(&bench).await, Outcome::Failed);
    assert_eq!(machine.did(), Vec::<String>::new());
    assert_eq!(machine.serves().as_deref(), Some(OLD));
    let back = "ALTER TABLE alembic_version RENAME other TO version_num";
    machine.schema.run(back).await;
    assert_eq!(after(&bench).await, Outcome::RolledBack);
    bench.assert_as_before(0).await;
    bench.done().await;
}
