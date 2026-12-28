/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:25:34.875670
+ Revised: 	2026/12/28 06:30:07.748385
*/

//! Reports on comments, reviews and profiles, and the addresses that are kept out.

use super::accounts::{refused, went_to};
use super::browser::{Browser, server, text};

const REPORTED: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Salt Roads', now(), now());
    INSERT INTO comments (id, user_id, title_id, text, created_at) VALUES (11, 1, 1, 'said', now());
    INSERT INTO comment_reports (comment_id, user_id, reason, created_at)
        VALUES (11, 2, '<s>why</s>', now());
    INSERT INTO reviews (id, user_id, title_id, text, rating, created_at, updated_at)
        VALUES (21, 1, 1, 'judged', 50, now(), now()), (22, 2, 1, 'fine', 60, now(), now());
    INSERT INTO review_reports (review_id, reporter_id, reason, created_at)
        VALUES (21, 2, '<s>why</s>', now()), (22, 1, '', now());
    INSERT INTO user_reports (reported_user_id, reporter_id, reason, created_at)
        VALUES (1, 2, '<s>why</s>', now());
    INSERT INTO banned_ips (id, ip, reason, created_at)
        VALUES (31, '198.51.100.7', '<s>why</s>', now());";

/// Where a report is dismissed, the page it is on, and what is left of it in the database.
const DISMISSALS: [[&str; 3]; 3] = [
    [
        "/admin/comments/11/dismiss-reports",
        "/admin/comments",
        "SELECT 1::text FROM comment_reports",
    ],
    [
        "/admin/reported-reviews/21/dismiss",
        "/admin/reported-reviews",
        "SELECT 1::text FROM review_reports WHERE review_id = 21",
    ],
    [
        "/admin/reported-users/1/dismiss",
        "/admin/reported-users",
        "SELECT 1::text FROM user_reports",
    ],
];

#[tokio::test]
async fn reports_are_answered_by_a_dismissal_that_changes_nothing_else() {
    let server = server(REPORTED).await;
    let browser = Browser::moderator(&server).await;
    for [page, list, left] in DISMISSALS {
        let shown = text(&browser.get(list).await);
        assert!(shown.contains("&lt;s&gt;why") && !shown.contains("<s>"));
        let answer = browser.post(page, "").await;
        refused(&answer, 422, "Pick a reason for this decision");
        let answer = browser.post(page, "reason=spam").await;
        refused(&answer, 422, "That reason doesn't fit this decision");
        went_to(&browser.post(page, "reason=no_breach").await, list);
        assert!(server.schema.lines(left).await.is_empty(), "{page}");
        let again = browser.post(page, "reason=no_breach").await;
        assert_eq!(again.status, 404, "{page}: {}", text(&again));
    }
    let kept = "SELECT (SELECT count(*) FROM comments) || ' ' || (SELECT count(*) FROM reviews)";
    assert_eq!(server.schema.lines(kept).await, ["1 2"]);
    let recorded = "SELECT action::text FROM moderation_decisions ORDER BY id";
    let expected = [
        "comment_report_dismissed",
        "review_report_dismissed",
        "profile_report_dismissed",
    ];
    assert_eq!(server.schema.lines(recorded).await, expected);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_review_is_removed_with_its_reports() {
    let server = server(REPORTED).await;
    let browser = Browser::moderator(&server).await;
    let page = "/admin/reported-reviews/21/delete";
    refused(
        &browser.post(page, "reason=no_breach").await,
        422,
        "That reason doesn't fit this decision",
    );
    went_to(
        &browser.post(page, "reason=spam").await,
        "/admin/reported-reviews",
    );
    refused(
        &browser.post(page, "reason=spam").await,
        404,
        "Review not found",
    );
    let left = "SELECT id::text FROM reviews";
    assert_eq!(server.schema.lines(left).await, ["22"]);
    let left = "SELECT review_id::text FROM review_reports";
    assert_eq!(server.schema.lines(left).await, ["22"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_address_is_let_in_again() {
    let server = server(REPORTED).await;
    let browser = Browser::admin(&server).await;
    let shown = text(&browser.get("/admin/bans").await);
    assert!(
        shown.contains("198.51.100.7") && shown.contains("&lt;s&gt;why") && !shown.contains("<s>")
    );
    went_to(
        &browser.post("/admin/bans/31/delete", "").await,
        "/admin/bans",
    );
    assert!(
        server
            .schema
            .lines("SELECT ip FROM banned_ips")
            .await
            .is_empty()
    );
    let again = browser.post("/admin/bans/31/delete", "").await;
    assert_eq!(again.status, 404, "{}", text(&again));
    let many = "INSERT INTO banned_ips (ip, reason, created_at)
        SELECT '2001:db8:' || to_hex(n) || '::1', 'x', now() - n * interval '1 minute'
        FROM generate_series(1, 501) n";
    server.schema.run(many).await;
    let shown = text(&browser.get("/admin/bans").await);
    assert!(shown.contains("Only the newest 500 are listed"));
    assert!(shown.contains("2001:db8:1f4::1") && !shown.contains("2001:db8:1f5::1"));
    let oldest = "DELETE FROM banned_ips WHERE ip LIKE '2001:db8:1f5:%'";
    server.schema.run(oldest).await;
    let shown = text(&browser.get("/admin/bans").await);
    assert!(shown.contains("500 entries") && !shown.contains("Only the newest"));
    server.stop().await.remove().await;
}
