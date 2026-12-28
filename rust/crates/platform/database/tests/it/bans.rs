/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.901873
+ Revised: 	2026/12/28 06:30:08.529579
*/

use chrono::{TimeDelta, Utc};
use renar_model_guard::network_of;
use renar_platform_database::{History, Outcome, Strike, TaskState};

use crate::{done, made, made_at_baseline, seeds};

const IP: &str = "203.0.113.7";

#[tokio::test]
async fn each_offence_is_punished_twice_as_long_until_the_last() {
    let (schema, database) = made().await;
    let limits = database
        .site_settings(&seeds(&[]))
        .await
        .expect("settings")
        .limits;
    let mut minutes = Vec::new();
    for count in 1..=5 {
        let strike = database
            .strike(IP, "a\0b", &limits)
            .await
            .expect("a strike");
        assert_eq!(strike.count, count);
        minutes.push(
            strike
                .until
                .map(|until| (until - Utc::now()).num_minutes() + 1),
        );
    }
    assert_eq!(minutes, [Some(60), Some(120), Some(240), Some(480), None]);
    assert_eq!(schema.lines("SELECT reason FROM strikes").await, ["ab"]);
    schema
        .run("UPDATE strikes SET last_offense_at = now() - interval '25 hours'")
        .await;
    let forgiven = database
        .strike(IP, &"x".repeat(300), &limits)
        .await
        .expect("a strike");
    assert!(matches!(
        forgiven,
        Strike {
            count: 1,
            until: Some(_)
        }
    ));
    let bans = database.temporary_bans(Utc::now()).await.expect("bans");
    assert_eq!(bans.len(), 1);
    let later = Utc::now() + TimeDelta::days(1);
    assert_eq!(database.forget_strikes(later).await.expect("forgotten"), 1);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_ban_for_good_is_stored_once() {
    let (schema, database) = made().await;
    for reason in ["first", "second"] {
        database.ban_ip(IP, reason).await.expect("a ban");
    }
    assert_eq!(database.banned_ips().await.expect("bans"), [IP]);
    assert_eq!(
        schema.lines("SELECT reason FROM banned_ips").await,
        ["first"]
    );
    done((schema, database)).await;
}

#[tokio::test]
async fn a_chore_keeps_what_the_admin_chose_when_it_is_recorded() {
    let (schema, database) = made().await;
    let state = || async {
        database
            .task_state("strike_cleanup")
            .await
            .expect("a state")
    };
    assert_eq!(
        state().await,
        TaskState {
            enabled: true,
            interval_minutes: None
        }
    );
    let row = "INSERT INTO periodic_task_runs (task_key, enabled, interval_minutes)
        VALUES ('strike_cleanup', false, 5)";
    schema.run(row).await;
    let run = Outcome {
        started: Utc::now(),
        status: "ok",
        detail: "3 strikes dropped".into(),
    };
    database
        .record_run("strike_cleanup", &run)
        .await
        .expect("recorded");
    assert_eq!(
        state().await,
        TaskState {
            enabled: false,
            interval_minutes: Some(5)
        }
    );
    let recorded = "SELECT last_status || ' ' || last_detail FROM periodic_task_runs";
    assert_eq!(schema.lines(recorded).await, ["ok 3 strikes dropped"]);
    done((schema, database)).await;
}

/// Any address of a home is that home: its offences add up, and one ban is enough.
#[tokio::test]
async fn the_addresses_of_one_network_are_one() {
    let (schema, database) = made().await;
    let limits = database.site_settings(&seeds(&[])).await;
    let limits = limits.expect("settings").limits;
    for (address, count) in [
        ("2001:db8:1:2::1", 1),
        ("2001:db8:1:2:aaaa::9", 2),
        ("2001:db8:1:3::1", 1),
        ("::ffff:203.0.113.7", 1),
        (IP, 2),
    ] {
        let strike = database.strike(address, "x", &limits).await;
        assert_eq!(strike.expect("a strike").count, count, "{address}");
    }
    let struck = "SELECT ip FROM strikes ORDER BY ip";
    let networks = ["2001:db8:1:2::", "2001:db8:1:3::", IP];
    assert_eq!(schema.lines(struck).await, networks);
    for address in ["2001:db8:1:2::3", "2001:db8:1:3::7", "2001:db8:1:3::8"] {
        database.ban_ip(address, "new").await.expect("a ban");
    }
    let banned = "SELECT ip FROM banned_ips ORDER BY id";
    let kept = ["2001:db8:1:2::3", "2001:db8:1:3::7"];
    assert_eq!(schema.lines(banned).await, kept);
    let lifted = database.lift_bans("2001:db8:1:2:ffff::").await;
    let lifted = lifted.expect("they are lifted");
    assert_eq!((lifted.bans, lifted.strikes), (1, 1));
    assert_eq!(schema.lines(banned).await, kept[1..]);
    assert_eq!(schema.lines(struck).await, networks[1..]);
    done((schema, database)).await;
}

/// What older versions stored for each address, in whichever form a proxy wrote it, is of its
/// network once the database is up to date.
#[tokio::test]
async fn bans_and_offences_of_older_versions_are_joined_by_network() {
    let (schema, database) = made_at_baseline().await;
    let old = "INSERT INTO banned_ips (ip, reason, created_at)
            VALUES ('::ffff:203.0.113.7', 'old', now()), ('::ffff:cb00:7107', 'old', now()),
                ('203.0.113.8', 'another', now()), ('2001:db8:1:2::1', 'old', now()),
                ('2001:db8:1:2::2', 'old', now()), ('unknown', 'odd', now());
        INSERT INTO strikes (ip, count, reason, last_offense_at)
            VALUES ('::ffff:203.0.113.7', 4, 'old', now()), ('203.0.113.7', 2, 'old', now()),
                ('2001:db8:1:2::1', 1, 'old', now()), ('2001:db8:1:2::2', 3, 'old', now());";
    schema.run(old).await;
    database.migrate(History::OURS).await.expect("up to date");
    let banned = "SELECT ip FROM banned_ips ORDER BY id";
    let kept = [
        "::ffff:203.0.113.7",
        "203.0.113.8",
        "2001:db8:1:2::1",
        "unknown",
    ];
    assert_eq!(schema.lines(banned).await, kept);
    let struck = "SELECT ip || ' ' || count FROM strikes ORDER BY ip";
    assert_eq!(
        schema.lines(struck).await,
        ["2001:db8:1:2:: 3", "203.0.113.7 4"]
    );
    database.ban_ip(IP, "new").await.expect("a ban");
    assert_eq!(schema.lines(banned).await, kept, "it is banned already");
    let lifted = database.lift_bans(IP).await.expect("they are lifted");
    assert_eq!((lifted.bans, lifted.strikes), (1, 1));
    assert_eq!(schema.lines(banned).await, kept[1..]);
    done((schema, database)).await;
}

#[tokio::test]
async fn an_address_written_as_ipv6_is_the_same_address() {
    let (schema, database) = made().await;
    let mapped = "::ffff:203.0.113.7";
    database.ban_ip(mapped, "new").await.expect("a ban");
    assert_eq!(database.banned_ips().await.expect("bans"), [IP]);
    let lifted = database.lift_bans(mapped).await.expect("it is lifted");
    assert_eq!(lifted.bans, 1);
    done((schema, database)).await;
}

/// The database works out the network of a ban by itself, and has to agree with the server.
#[tokio::test]
async fn the_database_knows_networks_as_the_server_does() {
    let (schema, database) = made().await;
    for address in [
        IP,
        "::ffff:203.0.113.7",
        "::ffff:cb00:7107",
        "::ffff:0.0.0.0",
        "::ffff:255.255.255.255",
        "2001:db8:1:2:3:4:5:6",
        "2001:DB8:0:0:1::",
        "2001:db8:0:1::",
        "::1",
        "::",
        "fe80::1%eth0",
        "unknown",
        "10.1",
        "203.0.113.7/24",
        "2001:db8::/32",
        "",
    ] {
        let known = schema
            .lines(&format!("SELECT address_network('{address}')"))
            .await;
        assert_eq!(known, [network_of(address)], "{address}");
    }
    done((schema, database)).await;
}

/// A ban is found and lifted by an index, however many there are.
#[tokio::test]
async fn a_ban_is_lifted_without_reading_the_others() {
    let (schema, database) = made().await;
    let many = "INSERT INTO banned_ips (ip, reason, created_at)
            SELECT '2001:db8:' || to_hex(n) || '::1', 'x', now() FROM generate_series(1, 5000) n;
        ANALYZE banned_ips;";
    schema.run(many).await;
    let plan = "EXPLAIN DELETE FROM banned_ips WHERE network = '2001:db8:7::'";
    let plan = schema.lines(plan).await.join("\n");
    assert!(plan.contains("ix_banned_ips_network"), "{plan}");
    let lifted = database.lift_bans("2001:db8:7::99").await;
    assert_eq!(lifted.expect("it is lifted").bans, 1);
    let mut work = database.begin().await.expect("a transaction");
    let shown = work.banned_addresses().await.expect("a list");
    assert_eq!((shown.newest.len(), shown.are_all), (500, false));
    drop(work);
    done((schema, database)).await;
}
