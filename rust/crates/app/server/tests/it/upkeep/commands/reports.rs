/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.081073
+ Revised: 	2026/12/25 20:06:22.670769
*/

//! What somebody reported, and the letters about it.

use super::super::bench::Bench;
use super::{NOBODY_THERE, done, misused, nobody_is_called_that, refused, run, told};
use crate::around::nobody;
use crate::panel::post::Post;

/// Ana wrote a comment, which Bea answered, and a review. Cai reported all of it, and Ana.
const TALK: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Salt Roads', now(), now());
    INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (11, 1, 1, NULL, 'one', now()), (12, 2, NULL, 11, 'two', now()),
            (13, 1, 1, NULL, 'apart', now());
    INSERT INTO comment_reports (comment_id, user_id, reason, created_at)
        VALUES (11, 3, 'rude', now());
    INSERT INTO reviews (id, user_id, title_id, text, rating, created_at, updated_at)
        VALUES (21, 1, 1, 'fine', 90, now(), now()), (22, 2, 1, 'poor', 10, now(), now());
    INSERT INTO review_reports (review_id, reporter_id, reason, created_at)
        VALUES (21, 3, 'x', now());
    INSERT INTO user_reports (reported_user_id, reporter_id, reason, created_at)
        VALUES (1, 3, 'x', now());";
const DECIDED: &str = "SELECT concat_ws(' ', username, action, reason, moderator, email_status,
    reporters_notified, note) FROM moderation_decisions ORDER BY id";

fn names(post: &Post) -> Vec<String> {
    post.taken().into_iter().map(|(name, _)| name).collect()
}

#[tokio::test]
async fn a_comment_goes_with_its_answers_and_everyone_is_told() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, TALK).await;
    let said = run(
        &bench,
        "comment-delete 11 --reason harassment --details rude",
    )
    .await;
    assert_eq!(said, done!("Removed comment 11 (author id 1)."));
    let decided = [
        "ana comment_removed harassment shell sent 1 rude",
        "bea comment_removed parent_removed shell sent 0",
    ];
    bench.has(DECIDED, &decided).await;
    assert_eq!(names(&post), ["ana", "bea", "cai"]);
    bench.has("SELECT id::text FROM comments", &["13"]).await;
    let again = run(&bench, "comment-delete 11 --reason spam").await;
    assert_eq!(again, refused("no comment has id 11"));
    bench.end().await;
}

#[tokio::test]
async fn what_breaks_no_rule_stays_and_who_reported_it_is_told() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, TALK).await;
    let words = ["comment-dismiss", "11", "--details", "fair criticism"];
    let said = told(&bench.app, NOBODY_THERE, &words).await;
    assert_eq!(said, done!("Dismissed 1 report(s) on comment 11."));
    let said = run(&bench, "review-dismiss 21").await;
    assert_eq!(said, done!("Dismissed 1 report(s) on review 21."));
    let said = run(&bench, "profile-dismiss Ana").await;
    let expected = "Dismissed 1 report(s) on the profile of 'ana' (id 1).";
    assert_eq!(said, done!(expected));
    let decided = [
        "ana comment_report_dismissed no_breach shell not_needed 1 fair criticism",
        "ana review_report_dismissed no_breach shell not_needed 1",
        "ana profile_report_dismissed no_breach shell not_needed 1",
    ];
    bench.has(DECIDED, &decided).await;
    assert_eq!(names(&post), ["cai", "cai", "cai"]);
    let left = "SELECT (SELECT count(*) FROM comments) || ' ' || (SELECT count(*) FROM reviews)";
    bench.has(left, &["3 2"]).await;
    for (line, why) in [
        ("comment-dismiss 11", "This comment has no reports"),
        ("review-dismiss 21", "This review has no reports"),
        ("profile-dismiss ana", "This user has no reports"),
    ] {
        assert_eq!(run(&bench, line).await, refused(why), "{line}");
    }
    bench.end().await;
}

#[tokio::test]
async fn a_review_goes_and_its_author_is_told() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, TALK).await;
    let said = run(&bench, "review-delete 21 --reason spam").await;
    assert_eq!(said, done!("Removed review 21 (author id 1)."));
    bench
        .has(DECIDED, &["ana review_removed spam shell sent 1"])
        .await;
    assert_eq!(names(&post), ["ana", "cai"]);
    bench.has("SELECT id::text FROM reviews", &["22"]).await;
    bench.end().await;
}

#[tokio::test]
async fn what_isnt_there_is_told_so() {
    let bench = Bench::new(nobody(), TALK).await;
    for (line, why) in [
        ("comment-delete 99 --reason spam", "no comment has id 99"),
        ("comment-dismiss 99", "no comment has id 99"),
        ("review-delete 99 --reason spam", "no review has id 99"),
        ("review-dismiss 99", "no review has id 99"),
        ("decision-resend 99", "Decision not found"),
    ] {
        assert_eq!(run(&bench, line).await, refused(why), "{line}");
    }
    nobody_is_called_that(&bench, &["profile-dismiss nobody"]).await;
    let wrong = [
        "comment-delete 11",
        "comment-delete --reason spam",
        "comment-delete one --reason spam",
        "comment-delete 11 --reason no_breach",
        "comment-dismiss 11 --reason spam",
        "review-delete 21",
        "review-dismiss",
        "profile-dismiss",
        "decision-resend",
        "decision-resend last",
    ];
    misused(&bench, &wrong).await;
    bench.has(DECIDED, &[]).await;
    bench.end().await;
}

/// One failed, one may be on its way, one was lost long ago and one arrived.
const LETTERS: &str = "INSERT INTO moderation_decisions (id, action, reason, moderator, user_id,
        username, from_report, created_at, email_status, reporters_notified)
    VALUES (1, 'account_suspended', 'spam', 'x', 1, 'ana', false, now(), 'failed', 0),
        (2, 'account_suspended', 'spam', 'x', 1, 'ana', false, now(), 'pending', 0),
        (3, 'account_suspended', 'spam', 'x', 1, 'ana', false, now() - interval '16 minutes',
            'pending', 0),
        (4, 'account_suspended', 'spam', 'x', 1, 'ana', false, now(), 'sent', 0);";

#[tokio::test]
async fn a_letter_is_sent_again_unless_the_server_may_be_sending_it() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, LETTERS).await;
    post.refuse(&["ana"]);
    let said = run(&bench, "decision-resend 1").await;
    let expected = "Sent the statement of decision 1 again: failed.";
    assert_eq!(
        said,
        done!(expected),
        "what became of it, not that it was tried"
    );
    post.refuse(&[]);
    for id in [1, 3] {
        let said = run(&bench, &format!("decision-resend {id}")).await;
        let expected = format!("Sent the statement of decision {id} again: sent.");
        assert_eq!(said, done!(&expected));
    }
    let why = "the server may still be sending it; try again in 15 minutes";
    assert_eq!(run(&bench, "decision-resend 2").await, refused(why));
    let why = "This statement can't be sent again";
    assert_eq!(run(&bench, "decision-resend 4").await, refused(why));
    assert_eq!(names(&post).len(), 3);
    let state = "SELECT email_status::text FROM moderation_decisions ORDER BY id";
    bench.has(state, &["sent", "pending", "sent", "sent"]).await;
    bench.end().await;
}
