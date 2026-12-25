/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.040526
+ Revised: 	2026/12/25 20:06:22.527857
*/

//! Moderation of a whole account.

use super::super::bench::Bench;
use super::{NOBODY_THERE, done, misused, nobody_is_called_that, refused, run, told};
use crate::around::nobody;
use crate::panel::post::Post;

const DECIDED: &str = "SELECT concat_ws(' ', username, action, reason, moderator, email_status,
    reporters_notified, measure_ended_at IS NULL, note) FROM moderation_decisions ORDER BY id";

#[tokio::test]
async fn an_account_is_banned_with_its_reasons_and_let_in_again() {
    let reported = "INSERT INTO user_reports (reported_user_id, reporter_id, reason, created_at)
        VALUES (1, 2, 'x', now())";
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, reported).await;
    let words = [
        "user-ban",
        "ana",
        "--reason",
        "spam",
        "--details",
        "- bulk posts",
    ];
    let said = told(&bench.app, NOBODY_THERE, &words).await;
    assert_eq!(said, done!("Banned 'ana' (id 1)."));
    // Everyone was told by the time the command ends.
    let decided = "ana account_suspended spam shell sent 1 t - bulk posts";
    bench.has(DECIDED, &[decided]).await;
    let names: Vec<_> = post.taken().into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["ana", "bea"]);
    let state = "SELECT banned || ' ' || ban_reason FROM users WHERE id = 1";
    bench.has(state, &["true banned by admin=shell"]).await;
    bench.has("SELECT id::text FROM user_reports", &[]).await;
    let again = run(&bench, "user-ban ana --reason spam").await;
    assert_eq!(again, refused("This account is already banned"));
    let said = run(&bench, "user-unban ana").await;
    assert_eq!(said, done!("Unbanned 'ana' (id 1)."));
    let ended = "SELECT id::text FROM users WHERE banned";
    bench.has(ended, &[]).await;
    let ended = "SELECT id::text FROM moderation_decisions WHERE measure_ended_at IS NULL";
    bench.has(ended, &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn the_last_admin_who_can_sign_in_is_not_banned() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at)
        VALUES (1, 'admin', now()), (2, 'admin', now()); UPDATE users SET banned = id = 2;";
    let bench = Bench::new(nobody(), first).await;
    let why = "ana: it is the last admin account; grant another admin first";
    let said = run(&bench, "user-ban ana --reason spam").await;
    assert_eq!(said, refused(why));
    bench.has(DECIDED, &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn the_right_to_review_is_given_and_taken() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, "").await;
    let (give, take) = ("user-review-whitelist ana", "user-review-unwhitelist ana");
    let may = "'ana' (id 1) may post reviews.";
    let may_not = "'ana' (id 1) may no longer post reviews.";
    let why = "This account is not on the review whitelist";
    assert_eq!(run(&bench, take).await, refused(why));
    assert_eq!(run(&bench, give).await, done!(may));
    bench
        .has("SELECT user_id::text FROM review_whitelist", &["1"])
        .await;
    assert_eq!(run(&bench, take).await, done!(may_not));
    bench.has(DECIDED, &[]).await;
    assert!(post.taken().is_empty(), "routine work is told to nobody");
    assert_eq!(run(&bench, give).await, done!(may));
    let measure = format!("{take} --reason spam");
    assert_eq!(run(&bench, &measure).await, done!(may_not));
    let decided = "ana review_rights_withdrawn spam shell sent 0";
    bench.has(DECIDED, &[&format!("{decided} t")]).await;
    assert_eq!(post.taken().len(), 1);
    assert_eq!(run(&bench, give).await, done!(may));
    bench.has(DECIDED, &[&format!("{decided} f")]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_measure_needs_somebody_and_a_rule() {
    let bench = Bench::new(nobody(), "").await;
    let lines = [
        "user-ban nobody --reason spam",
        "user-unban nobody",
        "user-review-whitelist nobody",
        "user-review-unwhitelist nobody",
    ];
    nobody_is_called_that(&bench, &lines).await;
    let wrong = [
        "user-ban ana",
        "user-ban --reason spam",
        "user-ban ana --reason no_breach",
        "user-ban ana --reason parent_removed",
        "user-ban ana --reason Spam",
        "user-review-unwhitelist ana --reason rude",
    ];
    misused(&bench, &wrong).await;
    bench
        .has("SELECT id::text FROM users WHERE banned", &[])
        .await;
    bench.end().await;
}
