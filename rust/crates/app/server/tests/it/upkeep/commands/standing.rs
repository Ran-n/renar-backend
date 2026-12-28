/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.217705
+ Revised: 	2026/12/28 09:32:43.226443
*/

//! The verified badge and premium.

use super::super::bench::Bench;
use super::{done, misused, nobody_is_called_that, refused, run};
use crate::around::nobody;
use crate::held::until_two_wait;

#[tokio::test]
async fn the_badge_is_given_taken_and_denied() {
    let bench = Bench::new(nobody(), "UPDATE users SET verification_requested = true").await;
    let state = "SELECT concat_ws(' ', verified, verification_requested) FROM users WHERE id = 1";
    for (line, said, now) in [
        ("user-verify Ana", "'ana' (id 1) is verified.", "t f"),
        (
            "user-unverify ana",
            "'ana' (id 1) is no longer verified.",
            "f f",
        ),
    ] {
        assert_eq!(run(&bench, line).await, done!(said));
        bench.has(state, &[now]).await;
    }
    let said = run(&bench, "user-verify-deny bea").await;
    let expected = "Turned down the verification request of 'bea' (id 2).";
    assert_eq!(said, done!(expected));
    let waiting = "SELECT username FROM users WHERE verification_requested ORDER BY id";
    bench.has(waiting, &["cai", "dan"]).await;
    let lines = [
        "user-verify nobody",
        "user-unverify nobody",
        "user-verify-deny nobody",
    ];
    nobody_is_called_that(&bench, &lines).await;
    misused(
        &bench,
        &["user-verify", "user-unverify a b", "user-verify-deny --yes"],
    )
    .await;
    bench.end().await;
}

const UNTIL: &str = "SELECT to_char(premium_until AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI')
    FROM users WHERE id = 1";

#[tokio::test]
async fn premium_is_given_for_days_until_a_day_and_for_good() {
    let first = "UPDATE users SET premium_until = '3000-01-01 05:06Z' WHERE id = 1";
    let bench = Bench::new(nobody(), first).await;
    for (line, said, until) in [
        (
            "--days 2",
            "has premium until 3000-01-03 05:06 UTC.",
            "3000-01-03 05:06",
        ),
        (
            "--until 2999-04-05",
            "has premium until 2999-04-05 00:00 UTC.",
            "2999-04-05 00:00",
        ),
        ("--forever", "has premium forever.", "9999-01-01 00:00"),
        ("--revoke", "has no premium.", ""),
    ] {
        let now = run(&bench, &format!("user-premium ana {line}")).await;
        assert_eq!(now, done!(&format!("'ana' (id 1) {said}")));
        bench.has(UNTIL, &[until]).await;
    }
    bench.end().await;
}

#[tokio::test]
async fn premium_for_no_time_is_not_given() {
    let bench = Bench::new(nobody(), "").await;
    for (line, why) in [
        ("--days 0", "days must be at least 1"),
        ("--days -5", "days must be at least 1"),
        ("--until 2000-01-01", "until_date must be in the future"),
    ] {
        let said = run(&bench, &format!("user-premium ana {line}")).await;
        assert_eq!(said, refused(why), "{line}");
    }
    let wrong = [
        "user-premium ana",
        "user-premium --forever",
        "user-premium ana --days 1 --forever",
        "user-premium ana --forever --revoke",
        "user-premium ana --days many",
        "user-premium ana --until soon",
    ];
    misused(&bench, &wrong).await;
    nobody_is_called_that(&bench, &["user-premium nobody --days 0"]).await;
    bench.has(UNTIL, &[""]).await;
    bench.end().await;
}

/// Two admins give two days each at the same moment.
#[tokio::test]
async fn two_grants_at_once_both_count() {
    let first = "UPDATE users SET premium_until = '3000-01-01 05:06Z' WHERE id = 1";
    let bench = Bench::new(nobody(), first).await;
    let account = "BEGIN; SELECT FROM users WHERE id = 1 FOR UPDATE";
    let mut held = bench.schema.stay(account).await;
    let let_go = async {
        until_two_wait(&bench.schema).await;
        assert!(held.tries("COMMIT").await, "the account is let go");
    };
    let grant = || run(&bench, "user-premium ana --days 2");
    let (one, other, ()) = tokio::join!(grant(), grant(), let_go);
    assert!(one.is_ok() && other.is_ok(), "{one:?}, {other:?}");
    bench.has(UNTIL, &["3000-01-05 05:06"]).await;
    bench.end().await;
}
