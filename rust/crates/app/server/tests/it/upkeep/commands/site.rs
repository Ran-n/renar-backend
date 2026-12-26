/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.165865
+ Revised: 	2026/12/26 01:26:07.828691
*/

//! What holds for the whole site.

use super::super::bench::Bench;
use super::{NOBODY_THERE, done, misused, refused, run, told};
use crate::around::nobody;
use crate::panel::heard::Heard;
use crate::panel::post::Post;

const SOON: &str = "The running server uses it within 5 seconds.";

#[tokio::test]
async fn a_setting_is_shown_and_changed() {
    let bench = Bench::new(nobody(), "").await;
    let all = run(&bench, "site-setting").await.expect("the settings");
    let lines: Vec<&str> = all.lines().collect();
    assert_eq!(lines.len(), 27);
    assert_eq!(lines[1], "invite_only = False");
    assert_eq!(lines[26], "deletion_grace_days = 30");
    let (heard, _guard) = Heard::listen();
    let said = run(&bench, "site-setting ban_minutes 37").await;
    assert_eq!(said, done!(&format!("ban_minutes = 37\n{SOON}")));
    let line = "admin=shell changed site setting ban_minutes:";
    assert_eq!(heard.with(line).len(), 1);
    let said = run(&bench, "site-setting ban_minutes").await;
    assert_eq!(said, done!("ban_minutes = 37"));
    let said = run(&bench, "site-setting ban_minutes 37").await;
    assert_eq!(said, done!("ban_minutes = 37 (unchanged)"));
    let said = run(&bench, "site-setting invite_only on").await;
    assert_eq!(said, done!(&format!("invite_only = True\n{SOON}")));
    let words = ["site-setting", "email_sender_name", "  The House  "];
    let said = told(&bench.app, NOBODY_THERE, &words).await;
    assert_eq!(
        said,
        done!(&format!("email_sender_name = The House\n{SOON}"))
    );
    let words = ["site-setting", "exempt_ips", "10.0.0.1, 0:0::1"];
    let said = told(&bench.app, NOBODY_THERE, &words).await;
    assert_eq!(said, done!(&format!("exempt_ips = 10.0.0.1, ::1\n{SOON}")));
    let stored = "SELECT concat_ws(' ', ban_minutes, invite_only, email_sender_name, exempt_ips)
        FROM site_settings";
    let kept = "37 t The House [\"10.0.0.1\", \"::1\"]";
    bench.has(stored, &[kept]).await;
    bench.end().await;
}

/// What is asked of a setting, and why it is refused.
const CANT_BE: [(&str, &str); 12] = [
    ("nope", "no site setting is called 'nope'"),
    ("nope 1", "no site setting is called 'nope'"),
    (
        "premium_style_enabled off",
        "no site setting is called 'premium_style_enabled'",
    ),
    (
        "ban_minutes 0",
        "ban_minutes: Input should be greater than or equal to 1",
    ),
    (
        "ban_minutes 1441",
        "ban_minutes: Input should be less than or equal to 1440",
    ),
    (
        "strike_ban_threshold 1",
        "strike_ban_threshold: the lowest value is 3",
    ),
    (
        "flood_ban_per_minute 600",
        "flood_ban_per_minute (600) must be above rate_limit_per_minute (600)",
    ),
    (
        "ban_minutes ten",
        "ban_minutes: Input should be a valid integer, unable to parse string as an integer",
    ),
    (
        "invite_only maybe",
        "invite_only: Input should be a valid boolean, unable to interpret input",
    ),
    (
        "email_sender_address nobody",
        "email_sender_address: Value error, not an e-mail address",
    ),
    (
        "exempt_ips not-an-ip",
        "Exempt IPs: 'not-an-ip' isn't an IP address",
    ),
    (
        "turnstile_dev_hostnames a:80",
        "Turnstile dev hostnames: 'a:80' isn't a host name",
    ),
];

#[tokio::test]
async fn a_setting_that_cant_be_stays_as_it_was() {
    let bench = Bench::new(nobody(), "").await;
    let before = run(&bench, "site-setting").await;
    for (line, why) in CANT_BE {
        let said = run(&bench, &format!("site-setting {line}")).await;
        assert_eq!(said, refused(why), "{line}");
    }
    let words = ["site-setting", "email_sender_name", " "];
    let why = "email_sender_name: String should have at least 1 character";
    assert_eq!(told(&bench.app, NOBODY_THERE, &words).await, refused(why));
    misused(&bench, &["site-setting a b c", "site-setting --all"]).await;
    assert_eq!(run(&bench, "site-setting").await, before);
    bench.end().await;
}

#[tokio::test]
async fn without_confirmation_nobody_is_left_waiting() {
    let first = "UPDATE users SET email_confirmed = (id > 3)";
    let bench = Bench::new(nobody(), first).await;
    let (heard, _guard) = Heard::listen();
    let said = run(&bench, "site-setting email_confirmation_enabled off").await;
    assert_eq!(
        said,
        done!(&format!("email_confirmation_enabled = False\n{SOON}"))
    );
    let state = "SELECT DISTINCT email_confirmed || ' ' || email_confirmation_bypassed FROM users
        WHERE id < 4";
    bench.has(state, &["true true"]).await;
    let line = "admin=shell disabled email confirmation: bulk-confirmed 3 accounts";
    assert_eq!(heard.with(line).len(), 1);
    bench.end().await;
}

#[tokio::test]
async fn a_perk_is_shown_and_switched_for_everyone() {
    let bench = Bench::new(nobody(), "").await;
    let all = run(&bench, "site-premium").await.expect("the perks");
    let expected = "style = on\nverification = on\nbackground = on\nthemes = on\n\
        progress_style = on\nepisode_label = on\nranking = on\nbadge_progress = on\n\
        badge_showcase = on";
    assert_eq!(all, expected);
    let said = run(&bench, "site-premium ranking off").await;
    assert_eq!(said, done!(&format!("ranking = off\n{SOON}")));
    let said = run(&bench, "site-premium ranking").await;
    assert_eq!(said, done!("ranking = off"));
    let stored = "SELECT concat_ws(' ', premium_ranking_enabled, premium_style_enabled)
        FROM site_settings";
    bench.has(stored, &["f t"]).await;
    let said = run(&bench, "site-premium ranking on").await;
    assert_eq!(said, done!(&format!("ranking = on\n{SOON}")));
    for line in ["site-premium nope", "site-premium nope off"] {
        let why = "Unknown premium feature";
        assert_eq!(run(&bench, line).await, refused(why), "{line}");
    }
    misused(
        &bench,
        &["site-premium ranking maybe", "site-premium a on b"],
    )
    .await;
    bench.end().await;
}

/// Ana, Bea, who is banned, and Cai, whose letter fails, are from before the texts.
const PEOPLE: &str = "UPDATE users SET created_at = '2026-12-01';
    UPDATE users SET created_at = '2026-01-01', banned = id = 2 WHERE id < 4";

#[tokio::test]
async fn the_legal_texts_are_told_with_the_owners_word_only() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, PEOPLE).await;
    post.refuse(&["cai"]);
    let why = "confirm the owner approved the text with --owner-approved";
    assert_eq!(run(&bench, "legal-notices-send").await, refused(why));
    misused(&bench, &["legal-notices-send all"]).await;
    bench
        .has("SELECT user_id::text FROM legal_notices", &[])
        .await;
    let line = "legal-notices-send --owner-approved";
    let first = "3 accounts told (2 in the app), 2 e-mails sent, 1 failed.";
    assert_eq!(run(&bench, line).await, done!(first));
    post.refuse(&[]);
    let second = "0 accounts told (0 in the app), 1 e-mails sent, 0 failed.";
    assert_eq!(run(&bench, line).await, done!(second));
    let mailed = "SELECT user_id::text FROM legal_notices WHERE emailed_at IS NOT NULL
        ORDER BY user_id";
    bench.has(mailed, &["1", "2", "3"]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_run_that_fails_is_told_as_a_failure() {
    let bench = Bench::new(nobody(), PEOPLE).await;
    bench.schema.run("DROP TABLE legal_notices CASCADE").await;
    let said = run(&bench, "legal-notices-send --owner-approved").await;
    let Err(renar_upkeep::commands::Refusal::Refused(why)) = said else {
        panic!("{said:?}");
    };
    assert!(why.starts_with("the database refused it: "), "{why}");
    assert!(
        why.ends_with("Anything committed before that point stays."),
        "{why}"
    );
    bench.end().await;
}
