/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:09.413844
+ Revised: 	2026/12/28 20:04:19.311608
*/

//! Telling the accounts that the legal texts changed.

use renar_outside_mail::MailStatus;

use super::accounts::went_to;
use super::browser::{Browser, beside, server, text};
use super::moderation::until;
use super::post::Post;
use crate::held;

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
    page_that_says(browser, "Last run").await
}

/// The page once it says this.
async fn page_that_says(browser: &Browser<'_>, words: &str) -> String {
    for _ in 0..400 {
        let shown = text(&browser.get(PAGE).await);
        if shown.contains(words) {
            return shown;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the page never said {words:?}");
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

/// Nobody waits for thousands of letters that a service without a key, or that refuses them all, will
/// never send. What is left goes with the next run.
#[tokio::test]
async fn a_mail_service_that_takes_nothing_ends_the_run() {
    let (post, outside) = Post::new();
    let many = format!(
        "{PEOPLE};
        INSERT INTO users (id, username, username_key, email, email_confirmed, password_hash, created_at)
        SELECT n, 'reader' || n, 'reader' || n, 'reader' || n || '@example.com', true, 'x', '2026-01-01'
        FROM generate_series(1001, 1030) n"
    );
    let server = beside(outside, &many).await;
    let browser = Browser::admin(&server).await;
    post.answer_everyone(Some(MailStatus::NotConfigured));
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    let shown = page_after_a_run(&browser).await;
    let last = "34 accounts told (33 in the app), 0 e-mails sent, 0 failed. e-mail isn";
    assert!(shown.contains(last), "{shown}");
    assert_eq!(post.taken().len(), 1);

    post.answer_everyone(Some(MailStatus::Failed));
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    page_that_says(
        &browser,
        "0 e-mails sent, 20 failed. the mail service refuses",
    )
    .await;
    let tried = post.taken();
    assert_eq!(tried.len(), 20);

    post.answer_everyone(None);
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    page_that_says(&browser, "33 e-mails sent, 0 failed.").await;
    // or addresses that are never taken would keep everybody after them from being told
    let first = post.first().expect("a letter");
    let is_new = tried.iter().all(|(name, _)| *name != first);
    assert!(is_new, "it began with {first}, tried before");
    assert_eq!(post.taken().len(), 33);
    server.stop().await.remove().await;
}

/// An account goes after the run read its name and before its turn: the others are told all the same.
#[tokio::test]
async fn an_account_deleted_during_the_run_keeps_nobody_from_being_told() {
    let (_post, outside) = Post::new();
    let server = beside(outside, PEOPLE).await;
    let browser = Browser::admin(&server).await;
    let database = held::beside(&server.schema);
    let mut deletion = database.begin().await.expect("a connection");
    deletion.remove_account(1).await.expect("it is deleted");
    went_to(&browser.post(SEND, "confirm=yes").await, PAGE);
    held::until_one_waits_for(&server.schema, "'users'::regclass").await;
    deletion.commit().await.expect("it is gone");
    let shown = page_after_a_run(&browser).await;
    let last = "Last run: 3 accounts told (2 in the app), 2 e-mails sent, 0 failed.";
    assert!(
        shown.contains(last) && shown.contains("0 to tell"),
        "{shown}"
    );
    database.close().await;
    server.stop().await.remove().await;
}
