/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.356656
+ Revised: 	2026/12/25 19:02:25.389205
*/

//! The commands for the server's own machine.

use std::io;

use renar_upkeep::commands::{Command, Console, Refusal, Said};

use super::bench::Bench;
use crate::around::nobody;

const NOBODY_THERE: Console = Console {
    is_terminal: false,
    ask: |_| Err(io::ErrorKind::UnexpectedEof.into()),
};

/// Someone who types this.
macro_rules! typing {
    ($text:literal) => {
        Console {
            is_terminal: true,
            ask: |_| Ok(concat!($text, "\n").to_owned()),
        }
    };
}

async fn at(bench: &Bench, console: Console, line: &str) -> Said {
    let mut words = line.split(' ').map(str::to_owned);
    let name = words.next().expect("a name");
    let command = Command::named(&name).expect("a command");
    command
        .run(bench.app.clone(), words.collect(), console)
        .await
}

async fn run(bench: &Bench, line: &str) -> Said {
    at(bench, NOBODY_THERE, line).await
}

fn refused(why: &str) -> Said {
    Err(Refusal::Refused(why.to_owned()))
}

#[tokio::test]
async fn a_task_is_shown_switched_and_given_an_interval() {
    let bench = Bench::new(nobody(), "").await;
    let all = run(&bench, "site-task").await.expect("the tasks");
    assert_eq!(all.lines().count(), 12);
    assert_eq!(
        all.lines().next(),
        Some("episode_check = on, every 360 min")
    );
    let off = run(&bench, "site-task title_gc off")
        .await
        .expect("it is off");
    assert_eq!(
        off,
        "title_gc = off, every 1440 min\nThe running server uses it within 5 seconds."
    );
    let slow = run(&bench, "site-task-interval title_gc 10080").await;
    assert!(
        slow.expect("it is slow")
            .starts_with("title_gc = off, every 10080 min\n")
    );
    for line in [
        "site-task nothing",
        "site-task nothing on",
        "site-task-interval nothing 5",
    ] {
        assert_eq!(
            run(&bench, line).await,
            refused("Unknown periodic task"),
            "{line}"
        );
    }
    for minutes in ["0", "10081", "-5"] {
        let line = format!("site-task-interval title_gc {minutes}");
        let why = "The interval must be 1-10080 minutes";
        assert_eq!(run(&bench, &line).await, refused(why), "{line}");
    }
    let kept = "SELECT enabled || ' ' || interval_minutes FROM periodic_task_runs";
    bench.has(kept, &["false 10080"]).await;
    bench.end().await;
}

#[tokio::test]
async fn one_called_wrongly_changes_nothing() {
    let bench = Bench::new(nobody(), "").await;
    for line in [
        "site-task title_gc maybe",
        "site-task title_gc on more",
        "site-task --force",
        "site-task-interval title_gc",
        "site-task-interval title_gc soon",
        "admin-unban",
        "admin-unban everyone",
        "badge-backfill --user",
        "app-release-delete --yes",
    ] {
        let said = run(&bench, line).await;
        assert!(matches!(said, Err(Refusal::Usage(_))), "{line}: {said:?}");
    }
    bench
        .has("SELECT task_key FROM periodic_task_runs", &[])
        .await;
    let help = run(&bench, "admin-unban --help").await.expect("the help");
    assert!(help.starts_with("usage: admin-unban IP\n"), "{help}");
    bench.end().await;
}

#[tokio::test]
async fn an_address_is_forgiven_its_bans_and_its_strikes() {
    let first = "INSERT INTO banned_ips (ip, reason, created_at) VALUES
            ('203.0.113.7', 'probe', now()), ('203.0.113.8', 'probe', now());
        INSERT INTO strikes (ip, count, reason, last_offense_at)
            VALUES ('203.0.113.7', 2, 'probe', now());";
    let bench = Bench::new(nobody(), first).await;
    let said = run(&bench, "admin-unban 203.0.113.7")
        .await
        .expect("it is lifted");
    let expected = "Lifted 1 permanent ban(s) and 1 strike record(s) for 203.0.113.7.\n";
    assert!(said.starts_with(expected), "{said}");
    bench
        .has("SELECT ip FROM banned_ips", &["203.0.113.8"])
        .await;
    let again = run(&bench, "admin-unban 203.0.113.7").await;
    assert_eq!(
        again,
        Ok("203.0.113.7 has no ban or strike recorded.".to_owned())
    );
    bench.end().await;
}

#[tokio::test]
async fn testers_are_listed_with_those_who_still_wait() {
    let bench = Bench::new(nobody(), "").await;
    let none = "No testers yet. Add one with: tester-add <e-mail>";
    assert_eq!(run(&bench, "tester-list").await, Ok(none.to_owned()));
    let some = "UPDATE users SET tester_since = '2026-02-03' WHERE id = 2;
        INSERT INTO tester_invites (email, created_at) VALUES ('eva@example.com', '2026-01-02');";
    bench.schema.run(some).await;
    let expected = "bea@example.com  bea  since 2026-02-03\n\
        eva@example.com  waiting since 2026-01-02";
    assert_eq!(run(&bench, "tester-list").await, Ok(expected.to_owned()));
    bench.end().await;
}

const RELEASES: &str = "INSERT INTO app_releases
        (id, platform, version, size_bytes, sha256, blake3, signature, uploaded_at)
    VALUES (1, 'windows', '1.9.0', 157601152, 's1', 'a1', 's', '2026-01-02 03:04:05+00'),
        (2, 'windows', '1.10.0', 104857, 's2', 'b2', NULL, '2026-01-02 03:04:05+00'),
        (3, 'android', '1.0.0', 1, 's3', 'c3', 's', '2026-01-02 03:04:05+00');";

#[tokio::test]
async fn a_release_is_deleted_once_its_id_is_typed() {
    let bench = Bench::new(nobody(), "").await;
    let none = run(&bench, "app-release-list").await;
    assert_eq!(none, Ok("No releases uploaded yet.".to_owned()));
    bench.schema.run(RELEASES).await;
    let list = run(&bench, "app-release-list").await.expect("the releases");
    let expected = [
        "android  1.0.0  id 3  0.0 MB  uploaded 2026-01-02 03:04 UTC",
        "windows  1.10.0  id 2  0.1 MB  uploaded 2026-01-02 03:04 UTC  unsigned",
        "windows  1.9.0  id 1  150.3 MB  uploaded 2026-01-02 03:04 UTC",
    ];
    assert_eq!(list.lines().collect::<Vec<_>>(), expected);

    let line = "app-release-delete 2";
    let why = "no terminal to confirm on; add --yes to run it from a script";
    assert_eq!(run(&bench, line).await, refused(why));
    let why = "the id typed doesn't match; nothing changed";
    assert_eq!(at(&bench, typing!("3"), line).await, refused(why));
    bench
        .has("SELECT count(*)::text FROM app_releases", &["3"])
        .await;
    let gone = at(&bench, typing!("2"), line).await;
    assert_eq!(gone, Ok(format!("Deleted {}.", expected[1])));
    assert_eq!(run(&bench, line).await, refused("No such release"));
    assert!(run(&bench, "app-release-delete 1 --yes").await.is_ok());
    bench.has("SELECT id::text FROM app_releases", &["3"]).await;
    bench.end().await;
}

/// Account 1 was evaluated before, so what it earns now would be news.
const EVALUATED: &str = "SELECT setval('titles_id_seq', 100);
    INSERT INTO user_streaks (user_id, last_day, run_days, longest)
    VALUES (1, '2020-06-01', 1, 1);";

#[tokio::test]
async fn badges_already_earned_are_added_without_telling() {
    let tapped = include_str!("../statistics/tapped.sql");
    let bench = Bench::new(nobody(), &format!("{tapped}{EVALUATED}")).await;
    let why = "no account has the id 77";
    assert_eq!(run(&bench, "badge-backfill --user 77").await, refused(why));
    let none = Ok("No new badges.".to_owned());
    assert_eq!(run(&bench, "badge-backfill --user 2").await, none);
    let added = "binge: 2\ndaily_streak: 1\nfinale: 1\non_air: 1\npremiere_night: 1";
    assert_eq!(run(&bench, "badge-backfill").await, Ok(added.to_owned()));
    let unseen = "SELECT id::text FROM user_badges WHERE seen_at IS NULL";
    bench.has(unseen, &[]).await;
    bench.has("SELECT id::text FROM notifications", &[]).await;
    assert_eq!(run(&bench, "badge-backfill").await, none);
    bench.end().await;
}
