/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:01.995686
+ Revised: 	2026/12/26 20:20:29.669552
*/

//! Invite codes.

use super::super::bench::Bench;
use super::{at, done, misused, refused, run, typing};
use crate::around::nobody;
use crate::panel::heard::Heard;

const ONE: &str = "INSERT INTO invite_codes
        (id, code, created_by_admin, max_uses, uses, expires_at, revoked, created_at)
    VALUES (1, 'opensesame', 'root', 3, 3, '2020-01-02 03:04Z', false, '2020-01-01');";

#[tokio::test]
async fn a_code_is_made_and_shown_but_never_logged() {
    let bench = Bench::new(nobody(), "").await;
    let (heard, _guard) = Heard::listen();
    let line = "invite-create --max-uses 5 --expires 2030-01-02T03:04+02:00";
    let said = run(&bench, line).await.expect("a code");
    let stored = "SELECT concat_ws(' ', code, created_by_admin, max_uses, uses) FROM invite_codes";
    let code = said.split(' ').next().expect("the code");
    let expected = format!("{code}  id 1  active  uses 0/5  expires 2030-01-02 01:04 UTC");
    assert_eq!(said, expected);
    bench.has(stored, &[&format!("{code} shell 5 0")]).await;
    assert_eq!(heard.with("admin=shell generated invite id=1").len(), 1);
    let revoked = run(&bench, &format!("invite-revoke {code}")).await;
    assert!(revoked.is_ok());
    heard.keeps(&[code]);
    let plain = run(&bench, "invite-create").await.expect("a code");
    assert!(
        plain.ends_with("  id 2  active  uses 0/unlimited  expires never"),
        "{plain}"
    );
    bench.end().await;
}

#[tokio::test]
async fn a_code_that_cant_be_is_not_made() {
    let bench = Bench::new(nobody(), "").await;
    for (line, why) in [
        ("--max-uses 0", "max_uses must be at least 1"),
        (
            "--max-uses many --expires soon",
            "max_uses must be a whole number",
        ),
        (
            "--max-uses 99999999999",
            "max_uses must be at most 2147483647",
        ),
        ("--expires soon", "Invalid expires_at format"),
    ] {
        let said = run(&bench, &format!("invite-create {line}")).await;
        assert_eq!(said, refused(why), "{line}");
    }
    misused(
        &bench,
        &[
            "invite-create 5",
            "invite-create --max-uses",
            "invite-list all",
        ],
    )
    .await;
    bench.has("SELECT code FROM invite_codes", &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn codes_are_listed_the_newest_first() {
    let bench = Bench::new(nobody(), "").await;
    let none = "No invite codes yet. Make one with: invite-create";
    assert_eq!(run(&bench, "invite-list").await, done!(none));
    bench.schema.run(ONE).await;
    let more = "INSERT INTO invite_codes (id, code, uses, revoked, created_at)
        VALUES (2, 'b', 0, true, '2021-01-01'), (3, 'c', 0, false, '2021-01-01')";
    bench.schema.run(more).await;
    let expected = "c  id 3  active  uses 0/unlimited  expires never\n\
        b  id 2  revoked  uses 0/unlimited  expires never\n\
        opensesame  id 1  active  uses 3/3  expires 2020-01-02 03:04 UTC";
    assert_eq!(run(&bench, "invite-list").await, done!(expected));
    bench.end().await;
}

#[tokio::test]
async fn a_code_is_stopped_restored_and_renewed() {
    let bench = Bench::new(nobody(), ONE).await;
    for (line, now) in [
        (
            "invite-revoke opensesame",
            "revoked  uses 3/3  expires 2020-01-02 03:04 UTC",
        ),
        (
            "invite-restore opensesame",
            "active  uses 3/3  expires 2020-01-02 03:04 UTC",
        ),
        (
            "invite-reset-uses opensesame",
            "active  uses 0/3  expires 2020-01-02 03:04 UTC",
        ),
        (
            "invite-restore-expiry opensesame --expires 2031-05-06",
            "active  uses 0/3  expires 2031-05-06 00:00 UTC",
        ),
        (
            "invite-restore-expiry opensesame",
            "active  uses 0/3  expires never",
        ),
    ] {
        let expected = format!("opensesame  id 1  {now}");
        assert_eq!(run(&bench, line).await, done!(&expected), "{line}");
    }
    let said = run(&bench, "invite-restore-expiry opensesame --expires soon").await;
    assert_eq!(said, refused("Invalid expires_at format"));
    let kept = "SELECT concat_ws(' ', uses, revoked, expires_at IS NULL) FROM invite_codes";
    bench.has(kept, &["0 f t"]).await;
    bench.end().await;
}

/// About one in 64 codes made before began with a dash, and one in 4096 with two.
#[tokio::test]
async fn an_old_code_that_begins_with_a_dash_is_no_option() {
    for code in ["-Ab_9-xYz01234", "--b_9-xYz01234"] {
        let bench = Bench::new(nobody(), &ONE.replace("opensesame", code)).await;
        for (line, now) in [
            ("invite-revoke CODE", "revoked  uses 3/3"),
            ("invite-restore CODE", "active  uses 3/3"),
            ("invite-reset-uses CODE", "active  uses 0/3"),
            ("invite-reset-uses -- CODE", "active  uses 0/3"),
        ] {
            let expected = format!("{code}  id 1  {now}  expires 2020-01-02 03:04 UTC");
            let said = run(&bench, &line.replace("CODE", code)).await;
            assert_eq!(said, done!(&expected), "{line}");
        }
        let renew = format!("invite-restore-expiry {code} --expires 2031-05-06");
        let expected = format!("{code}  id 1  active  uses 0/3  expires 2031-05-06 00:00 UTC");
        assert_eq!(run(&bench, &renew).await, done!(&expected));
        misused(&bench, &["invite-revoke --yes", "invite-delete --sure"]).await;
        let said = run(&bench, &format!("invite-delete {code} --yes")).await;
        assert_eq!(said, done!("Deleted invite code id 1."));
        bench.end().await;
    }
}

#[tokio::test]
async fn a_code_is_deleted_once_it_is_typed() {
    let bench = Bench::new(nobody(), ONE).await;
    let line = "invite-delete opensesame";
    let why = "no terminal to confirm on; add --yes to run it from a script";
    assert_eq!(run(&bench, line).await, refused(why));
    let why = "the code typed doesn't match; nothing changed";
    assert_eq!(at(&bench, typing!("opensesam"), line).await, refused(why));
    let gone = "Deleted invite code id 1.";
    assert_eq!(at(&bench, typing!("opensesame"), line).await, done!(gone));
    bench.schema.run(ONE).await;
    let sure = run(&bench, "invite-delete --yes opensesame").await;
    assert_eq!(sure, done!(gone));
    bench.has("SELECT code FROM invite_codes", &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_code_nobody_made_is_told_so() {
    let bench = Bench::new(nobody(), ONE).await;
    for name in [
        "revoke",
        "restore",
        "restore-expiry",
        "reset-uses",
        "delete",
    ] {
        let said = run(&bench, &format!("invite-{name} nosuchcode")).await;
        assert_eq!(said, refused("no invite code is that one"), "{name}");
        misused(&bench, &[&format!("invite-{name}")]).await;
    }
    // The code is looked for before the day is read.
    let said = run(&bench, "invite-restore-expiry nosuchcode --expires soon").await;
    assert_eq!(said, refused("no invite code is that one"));
    bench.end().await;
}
