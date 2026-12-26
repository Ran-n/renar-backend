/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:25:34.840854
+ Revised: 	2026/12/26 01:26:07.122169
*/

//! What a moderator decides about accounts and comments, and the letters that tell people.

use super::accounts::{refused, went_to};
use super::browser::{Browser, beside, server, text};
use super::post::Post;
use crate::running::Running;

/// Account 1 asks, account 2 answers it, and account 3 answers that and reported both.
const TALK: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Salt Roads', now(), now());
    INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (11, 1, 1, NULL, 'one <b>asks</b>', now()), (12, 2, NULL, 11, 'two answers', now()),
            (13, 3, NULL, 12, 'three goes on', now()), (14, 1, 1, NULL, 'apart', now()),
            (15, 10, 1, NULL, 'a moderator speaks', now());
    INSERT INTO comment_reports (comment_id, user_id, reason, created_at)
        VALUES (11, 3, 'rude', now()), (12, 3, '', now());";
/// The account, what was done, why, whether it was reported, and what became of its letter.
const DECISIONS: &str = "SELECT concat_ws(' ', username, action, reason, from_report, email_status)
    FROM moderation_decisions ORDER BY id";

/// Waits for the letters of a decision, which go out after the answer.
pub async fn until(server: &Running, query: &str, expected: &[&str]) {
    for _ in 0..400 {
        if server.schema.lines(query).await == expected {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(server.schema.lines(query).await, expected);
}

/// Whom the letters are for, without what they say.
fn names(post: &Post) -> Vec<String> {
    post.taken().into_iter().map(|(name, _)| name).collect()
}

/// Sends a form twice at the same time, and gives the two statuses in order.
async fn twice(browser: &Browser<'_>, page: &str) -> [u16; 2] {
    let form = "reason=spam";
    let (one, two) = tokio::join!(browser.post(page, form), browser.post(page, form));
    let mut both = [one.status, two.status];
    both.sort_unstable();
    both
}

#[tokio::test]
async fn a_comment_needs_a_reason_to_go_and_goes_once() {
    let server = server(TALK).await;
    let browser = Browser::moderator(&server).await;
    let page = "/admin/comments/14/delete";
    let answer = browser.post(page, "").await;
    refused(&answer, 422, "Pick a reason for this decision");
    let answer = browser.post(page, "reason=no_breach").await;
    refused(&answer, 422, "That reason doesn't fit this decision");
    let long = format!("reason=spam&details={}", "x".repeat(1001));
    assert_eq!(browser.post(page, &long).await.status, 422);
    assert_eq!(twice(&browser, page).await, [303, 404]);
    let answer = browser.post(page, "reason=spam").await;
    refused(&answer, 404, "Comment not found");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_comment_goes_with_its_answers_and_everyone_is_told_once() {
    let (post, outside) = Post::new();
    let server = beside(outside, TALK).await;
    let browser = Browser::moderator(&server).await;
    let page = "/admin/comments/11/delete?user_id=1";
    let form = "reason=harassment&details=+It+is+%3Crude%3E+";
    let answer = browser.post(page, form).await;
    went_to(&answer, "/admin/comments?user_id=1");
    let decided = [
        "seed_plain comment_removed harassment t sent",
        "seed_full comment_removed parent_removed t sent",
        "seed_long comment_removed parent_removed f sent",
    ];
    until(&server, DECISIONS, &decided).await;
    let told = "SELECT decision_id || ' ' || reporter_id || ' ' || email_status
        FROM moderation_decision_reporters ORDER BY decision_id";
    until(&server, told, &["1 3 sent", "2 3 sent"]).await;
    let letters = post.taken();
    let names: Vec<_> = letters.iter().map(|(name, _)| name.as_str()).collect();
    let expected = [
        "seed_full",
        "seed_long",
        "seed_long",
        "seed_long",
        "seed_plain",
    ];
    assert_eq!(names, expected);
    let owner = &letters[4].1;
    assert!(owner.contains("It is <rude>") && owner.contains("It is &lt;rude&gt;"));
    assert!(owner.contains("one &lt;b&gt;asks&lt;/b&gt;"));
    let gl = "Eliminamos un dos teus comentarios.";
    assert!(letters[0].1.contains(gl), "in the reader's language");
    let left = "SELECT id::text FROM comments ORDER BY id";
    assert_eq!(server.schema.lines(left).await, ["14", "15"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_moderator_does_nothing_to_what_somebody_with_a_role_wrote() {
    let server = server(TALK).await;
    let moderator = Browser::moderator(&server).await;
    for page in [
        "/admin/comments/15/delete",
        "/admin/users/9/ban",
        "/admin/users/9/verify",
        "/admin/reported-users/9/dismiss",
    ] {
        let answer = moderator.post(page, "reason=spam").await;
        assert_eq!(answer.status, 403, "{page}");
    }
    let shown = text(&moderator.get("/admin/comments").await);
    assert!(shown.contains("/comments/14/delete") && !shown.contains("/comments/15/delete"));
    let admin = Browser::admin(&server).await;
    assert!(text(&admin.get("/admin/comments").await).contains("/comments/15/delete"));
    went_to(
        &admin.post("/admin/comments/15/delete", "reason=spam").await,
        "/admin/comments",
    );
    server.stop().await.remove().await;
}

/// Whoever deletes a comment deletes what is beneath it: a moderator, only when nobody else with a
/// role wrote any of that.
#[tokio::test]
async fn a_moderator_deletes_no_thread_with_an_answer_of_somebody_with_a_role() {
    let deep = "INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (16, 9, NULL, 13, 'the admin, deep down', now()),
            (17, 10, NULL, 14, 'the moderator', now());";
    let server = server(&format!("{TALK} {deep}")).await;
    let moderator = Browser::moderator(&server).await;
    let reason = "reason=spam";
    let direct = moderator.post("/admin/comments/16/delete", reason).await;
    for page in ["/admin/comments/11/delete", "/admin/comments/13/delete"] {
        let answer = moderator.post(page, reason).await;
        assert_eq!((answer.status, text(&answer)), (403, text(&direct)));
    }
    assert!(server.schema.lines(DECISIONS).await.is_empty());
    let page = text(&moderator.get("/admin/comments").await);
    let offered = [11, 12, 13, 14].map(|id| page.contains(&format!("/comments/{id}/delete")));
    assert_eq!(offered, [false, false, false, true]);
    assert!(page.contains("/comments/11/dismiss-reports"));
    // Their own answer is theirs to delete, and reports are no reason to refuse.
    let own = moderator.post("/admin/comments/14/delete", reason).await;
    went_to(&own, "/admin/comments");
    let kept = moderator
        .post("/admin/comments/11/dismiss-reports", "reason=no_breach")
        .await;
    went_to(&kept, "/admin/comments");
    let admin = Browser::admin(&server).await;
    let gone = admin.post("/admin/comments/11/delete", reason).await;
    went_to(&gone, "/admin/comments");
    let left = "SELECT id::text FROM comments ORDER BY id";
    assert_eq!(server.schema.lines(left).await, ["15"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_account_is_suspended_once_and_let_in_again() {
    let reported = "INSERT INTO user_reports (reported_user_id, reporter_id, reason, created_at)
        VALUES (1, 2, 'x', now())";
    let (post, outside) = Post::new();
    let server = beside(outside, reported).await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/users/1/ban";
    let answer = browser.post(page, "").await;
    refused(&answer, 422, "Pick a reason for this decision");
    assert_eq!(twice(&browser, page).await, [303, 409]);
    let answer = browser.post(page, "reason=spam").await;
    refused(&answer, 409, "This account is already banned");
    let decided = ["seed_plain account_suspended spam t sent"];
    until(&server, DECISIONS, &decided).await;
    let told = "SELECT email_status::text FROM moderation_decision_reporters";
    until(&server, told, &["sent"]).await;
    assert_eq!(names(&post), ["seed_full", "seed_plain"]);
    let reports = "SELECT 1::text FROM user_reports";
    assert!(server.schema.lines(reports).await.is_empty());
    let state = "SELECT concat_ws(' ', banned, measure_ended_at IS NULL)
        FROM users JOIN moderation_decisions ON user_id = users.id";
    assert_eq!(server.schema.lines(state).await, ["t t"]);
    let answer = browser.post("/admin/users/1/unban", "").await;
    went_to(&answer, "/admin/users");
    assert_eq!(server.schema.lines(state).await, ["f f"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_new_name_and_a_closing_as_measures_are_told_to_their_owner() {
    let (post, outside) = Post::new();
    let server = beside(outside, "").await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/users/1/edit";
    let form = "username=Quiet+One&reason=harassment";
    went_to(&browser.post(page, form).await, "/admin/users/1");
    until(
        &server,
        DECISIONS,
        &["seed_plain username_reset harassment f sent"],
    )
    .await;
    let letters = post.taken();
    assert!(letters[0].1.contains("Your new username is Quiet One."));
    went_to(
        &browser.post("/admin/users/1/delete", "reason=spam").await,
        "/admin/users",
    );
    until(
        &server,
        "SELECT concat_ws(' ', username, action, user_id, email_status, content_excerpt,
            measure_ended_at IS NULL) FROM moderation_decisions ORDER BY id",
        &[
            "seed_plain username_reset sent seed_plain f",
            "Quiet One account_closed sent f",
        ],
    )
    .await;
    assert_eq!(post.taken()[0].0, "seed_plain", "at the address it had");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_right_to_review_is_withdrawn_and_given_back() {
    let server = server("").await;
    let browser = Browser::moderator(&server).await;
    let (take, give) = (
        "/admin/users/2/unwhitelist-review",
        "/admin/users/2/whitelist-review",
    );
    went_to(&browser.post(take, "reason=spam").await, "/admin/users/2");
    let why = "This account is not on the review whitelist";
    refused(&browser.post(take, "reason=spam").await, 409, why);
    until(
        &server,
        DECISIONS,
        &["seed_full review_rights_withdrawn spam f sent"],
    )
    .await;
    let ended = "SELECT 1::text FROM moderation_decisions WHERE measure_ended_at IS NOT NULL";
    assert!(server.schema.lines(ended).await.is_empty());
    // Two at once give it once.
    let (one, two) = tokio::join!(browser.post(give, ""), browser.post(give, ""));
    assert_eq!([one.status, two.status], [303, 303]);
    let listed = "SELECT user_id::text FROM review_whitelist";
    assert_eq!(server.schema.lines(listed).await, ["2"]);
    assert_eq!(server.schema.lines(ended).await.len(), 1);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_letter_that_failed_is_sent_again_to_only_who_missed_it() {
    let (post, outside) = Post::new();
    let server = beside(outside, TALK).await;
    let browser = Browser::moderator(&server).await;
    post.refuse(&["seed_long"]);
    went_to(
        &browser
            .post("/admin/comments/12/delete", "reason=spam")
            .await,
        "/admin/comments",
    );
    let state = "SELECT concat_ws(' ', d.username, d.email_status, r.email_status)
        FROM moderation_decisions d LEFT JOIN moderation_decision_reporters r ON r.decision_id = d.id
        ORDER BY d.id";
    until(
        &server,
        state,
        &["seed_full sent failed", "seed_long failed"],
    )
    .await;
    let shown = text(&browser.get("/admin/decisions").await);
    assert!(shown.contains("/decisions/1/resend") && shown.contains("/decisions/2/resend"));
    post.taken();
    post.refuse(&[]);
    went_to(
        &browser.post("/admin/decisions/1/resend", "").await,
        "/admin/decisions",
    );
    until(&server, state, &["seed_full sent sent", "seed_long failed"]).await;
    assert_eq!(names(&post), ["seed_long"]);
    let shown = text(&browser.get("/admin/decisions").await);
    assert!(!shown.contains("/decisions/1/resend"));
    let why = "This statement can't be sent again";
    refused(
        &browser.post("/admin/decisions/1/resend", "").await,
        409,
        why,
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_letter_lost_to_a_restart_can_be_sent_again() {
    let lost = "INSERT INTO moderation_decisions (action, reason, moderator, user_id, username,
            from_report, created_at, email_status, reporters_notified, new_username)
        VALUES ('comment_removed', 'spam', 'seed_role', 1, 'seed_plain', false, now(), 'pending', 0, NULL),
            ('comment_removed', 'spam', 'seed_role', NULL, 'gone', false, now(), 'failed', 0, NULL),
            ('username_reset', 'spam', 'seed_role', 1, 'older', false, now(), 'failed', 0, NULL)";
    let (post, outside) = Post::new();
    let server = beside(outside, lost).await;
    let browser = Browser::moderator(&server).await;
    let missing = browser.post("/admin/decisions/99/resend", "").await;
    refused(&missing, 404, "Decision not found");
    let page = |id: i32| format!("/admin/decisions/{id}/resend");
    let why = "This statement can't be sent again";
    refused(&browser.post(&page(2), "").await, 409, why);
    let nameless = "This statement can't be sent again: the name it gave wasn't recorded";
    refused(&browser.post(&page(3), "").await, 409, nameless);
    went_to(&browser.post(&page(1), "").await, "/admin/decisions");
    let state = "SELECT email_status::text FROM moderation_decisions ORDER BY id";
    until(&server, state, &["sent", "failed", "failed"]).await;
    assert_eq!(post.taken().len(), 1);
    server.stop().await.remove().await;
}
