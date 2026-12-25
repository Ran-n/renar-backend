/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:09.413844
+ Revised: 	2026/12/25 18:39:09.413844
*/

//! Telling the accounts that the legal texts changed.

use super::accounts::went_to;
use super::browser::{Browser, beside, server, text};
use super::moderation::until;
use super::post::Post;

/// Only four accounts are left with anything to be told, one of them banned and one of them
/// without a confirmed address, and a fifth is from after the texts.
const PEOPLE: &str = "UPDATE users SET created_at = '2026-12-01' WHERE id NOT IN (1, 2, 4, 5);
    UPDATE users SET created_at = '2026-01-01', email_confirmed = id <> 5 WHERE id IN (1, 2, 4, 5)";
const TOLD: &str = "SELECT concat_ws(' ', user_id, applies_on - current_date,
        notified_at IS NOT NULL, emailed_at IS NOT NULL) FROM legal_notices ORDER BY user_id";

const SEND: &str = "/admin/legal-notices/send";
const PAGE: &str = "/admin/legal-notices";

/// The page once a run ended.
async fn page_after_a_run(browser: &Browser<'_>) -> String {
    for _ in 0..400 {
        let shown = text(&browser.get(PAGE).await);
        if shown.contains("Last run") {
            return shown;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("no run ended");
}

#[tokio::test]
async fn nobody_is_told_without_the_owners_word() {
    let server = server(PEOPLE).await;
    let browser = Browser::admin(&server).await;
    let answer = browser.post(SEND, "").await;
    let told = text(&answer);
    assert!(answer.status == 422 && told.contains("Tick the box to confirm"));
    assert!(told.contains("4 to tell") && told.contains("<strong>2026-11-23</strong>"));
    assert!(server.schema.lines(TOLD).await.is_empty());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn each_account_is_told_once_and_a_failed_letter_goes_later() {
    let (post, outside) = Post::new();
    let server = beside(outside, PEOPLE).await;
    let browser = Browser::admin(&server).await;
    post.refuse(&["seed_full"]);
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    let told = ["1 30 t t", "2 30 t f", "4 30 f t", "5 30 t f"];
    until(&server, TOLD, &told).await;
    let shown = page_after_a_run(&browser).await;
    let last = "Last run: 4 accounts told (3 in the app), 2 e-mails sent, 1 failed.";
    assert!(shown.contains(last) && shown.contains("0 to tell"));
    let letters = post.taken();
    let gl = "Renar: cambiaron os nosos Termos";
    assert!(letters[1].1.starts_with(gl), "in Galician");
    post.refuse(&[]);
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    let told = ["1 30 t t", "2 30 t t", "4 30 f t", "5 30 t f"];
    until(&server, TOLD, &told).await;
    assert_eq!(post.taken().len(), 1);
    let notices = "SELECT user_id::text FROM notifications WHERE kind = 'legal_update'
        ORDER BY user_id";
    assert_eq!(server.schema.lines(notices).await, ["1", "2", "5"]);
    server.stop().await.remove().await;
}
