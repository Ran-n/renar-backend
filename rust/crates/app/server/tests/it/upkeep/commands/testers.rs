/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.260919
+ Revised: 	2026/12/27 21:29:39.330112
*/

//! The closed test's list. Showing it is tested beside the other commands.

use super::super::bench::Bench;
use super::{NOBODY_THERE, done, misused, refused, run, told};
use crate::around::nobody;
use crate::panel::heard::Heard;

const WAITING: &str = "SELECT email FROM tester_invites ORDER BY email";
const PERKS: &str = "SELECT concat_ws(' ', username, tester_since IS NOT NULL, premium_until)
    FROM users WHERE premium_until IS NOT NULL OR tester_since IS NOT NULL ORDER BY id";

#[tokio::test]
async fn a_proved_address_gets_the_perks_at_once_and_another_waits() {
    let first = "UPDATE users SET email_confirmation_bypassed = true WHERE id = 2;
        UPDATE users SET email_confirmed = false WHERE id = 3;
        SET TIME ZONE 'UTC';";
    let bench = Bench::new(nobody(), first).await;
    let (heard, _guard) = Heard::listen();
    let words = [
        "tester-add",
        " Ana@Example.com",
        "bea@example.com",
        "cai@example.com",
    ];
    let said = told(&bench.app, NOBODY_THERE, &words).await;
    let expected = "Ana@example.com: has the tester perks now\n\
        bea@example.com: waiting for its account\n\
        cai@example.com: waiting for its account";
    assert_eq!(said, done!(expected));
    let since = bench
        .schema
        .lines("SELECT tester_since::text FROM users WHERE id = 1")
        .await;
    let said = run(&bench, "tester-add ana@example.com").await;
    assert_eq!(said, done!("ana@example.com: had the tester perks already"));
    let still = bench
        .schema
        .lines("SELECT tester_since::text FROM users WHERE id = 1")
        .await;
    assert_eq!(still, since);
    bench
        .has(WAITING, &["bea@example.com", "cai@example.com"])
        .await;
    let forever = "SELECT username FROM users WHERE premium_until = '9999-01-01Z'";
    bench.has(forever, &["ana"]).await;
    assert_eq!(
        heard.with("admin=shell added 3 tester address(es)").len(),
        1
    );
    heard.keeps(&["example.com"]);
    bench.end().await;
}

#[tokio::test]
async fn one_bad_address_adds_none() {
    let bench = Bench::new(nobody(), "").await;
    let said = run(&bench, "tester-add ana@example.com nowhere").await;
    let why = "'nowhere' is not an e-mail address; nothing changed";
    assert_eq!(said, refused(why));
    misused(
        &bench,
        &["tester-add", "tester-remove", "tester-remove a b"],
    )
    .await;
    bench.has(WAITING, &[]).await;
    bench.has(PERKS, &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn the_mark_is_taken_and_premium_stays() {
    let bench = Bench::new(nobody(), "").await;
    let add = "tester-add ana@example.com later@example.com";
    assert!(run(&bench, add).await.is_ok());
    let gone = "no longer a tester. Premium already given stays; user-premium --revoke takes it.";
    for address in ["Ana@example.com", "later@example.com"] {
        let said = run(&bench, &format!("tester-remove {address}")).await;
        assert_eq!(said, done!(&format!("{address}: {gone}")));
    }
    bench.has(WAITING, &[]).await;
    let kept = "SELECT concat_ws(' ', username, tester_since IS NULL) FROM users
        WHERE premium_until IS NOT NULL";
    bench.has(kept, &["ana t"]).await;
    let said = run(&bench, "tester-remove ana@example.com").await;
    assert_eq!(said, refused("no tester has that address"));
    // Both commands read an address as the sign-up does, however its letters are written.
    let added = run(&bench, "tester-add jos\u{e9}@b\u{fc}cher.example").await;
    assert!(added.is_ok(), "{added:?}");
    bench.has(WAITING, &["jos\u{e9}@b\u{fc}cher.example"]).await;
    let removed = run(&bench, "tester-remove Jose\u{301}@xn--bcher-kva.example").await;
    assert!(removed.is_ok(), "{removed:?}");
    bench.has(WAITING, &[]).await;
    bench.end().await;
}
