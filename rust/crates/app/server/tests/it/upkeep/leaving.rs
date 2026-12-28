/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.432286
+ Revised: 	2026/12/28 06:30:07.811922
*/

//! Accounts and exports whose time is over.

use super::bench::Bench;
use crate::around::nobody;

const NAMES: &str = "SELECT username FROM users ORDER BY id";

#[tokio::test]
async fn accounts_nobody_confirmed_go_after_the_days_set() {
    // ana is new, bea confirmed, cai may go without, and dan's time is over.
    let first = "UPDATE users SET email_confirmed = (id = 2);
        UPDATE users SET created_at = now() WHERE id IN (1, 3);
        UPDATE users SET created_at = now() - interval '400 days' WHERE id = 4;
        INSERT INTO email_confirmation_codes (user_id, code_hash, purpose, created_at, expires_at)
            VALUES (2, 'old', 'x', now(), now() - interval '25 hours'),
                (2, 'new', 'x', now(), now() - interval '23 hours');";
    let bench = Bench::new(nobody(), first).await;
    let turn = bench.turn("email_confirmation_cleanup").await;
    assert_eq!(turn, "ok: 1 accounts removed, 1 codes forgotten");
    let codes = "SELECT code_hash FROM email_confirmation_codes";
    bench.has(codes, &["new"]).await;
    bench.has(NAMES, &["ana", "bea", "cai"]).await;
    bench
        .has("SELECT username FROM released_usernames", &["dan"])
        .await;
    bench.end().await;
}

/// ana asked long ago and bea just now; ana's things and an old decision about her.
const ASKED: &str = "UPDATE users SET deletion_requested_at = now() - interval '400 days'
        WHERE id = 1;
    UPDATE users SET deletion_requested_at = now() WHERE id = 2;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'A', now(), now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        VALUES (1, 1, 1, 'watching', 0, false, now(), now());
    INSERT INTO released_usernames (username, username_key, released_at)
        VALUES ('old', 'old', now() - interval '4000 days'), ('new', 'new', now());
    INSERT INTO export_jobs (user_id, queued_at, finished) VALUES (1, now(), true);
    INSERT INTO login_events (user_id, created_at)
        VALUES (2, now() - interval '401 days'), (2, now() - interval '399 days');
    INSERT INTO request_days (user_id, day, count)
        VALUES (2, current_date - 402, 5), (2, current_date - 398, 6);";

#[tokio::test]
async fn an_account_goes_with_its_things_once_its_grace_is_over() {
    let bench = Bench::new(nobody(), ASKED).await;
    let exports = bench.app.settings.media_dir.join("exports");
    std::fs::create_dir_all(&exports).expect("a folder");
    std::fs::write(exports.join("1.7z"), b"x").expect("an export");
    let turn = bench.turn("account_purge").await;
    let told = "ok: 1 accounts removed, 1 released usernames forgotten, \
        0 moderation decisions deleted, 1 sign-ins and 1 days of requests forgotten";
    assert_eq!(turn, told);
    bench.has(NAMES, &["bea", "cai", "dan"]).await;
    bench.has("SELECT id::text FROM media_items", &[]).await;
    bench
        .has("SELECT count(*)::text FROM login_events", &["1"])
        .await;
    bench
        .has("SELECT count::text FROM request_days", &["6"])
        .await;
    let names = "SELECT username FROM released_usernames ORDER BY id";
    bench.has(names, &["new", "ana"]).await;
    assert!(!exports.join("1.7z").exists());
    bench.end().await;
}

#[tokio::test]
async fn the_last_admin_stays_and_the_others_go_all_the_same() {
    let first = "UPDATE users SET deletion_requested_at = now() - interval '400 days'
            WHERE id IN (1, 2);
        INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (1, 'admin', now());";
    let bench = Bench::new(nobody(), first).await;
    let turn = bench.turn("account_purge").await;
    assert_eq!(turn, "error: purge failed, see server logs");
    bench.has(NAMES, &["ana", "cai", "dan"]).await;
    bench.end().await;
}

#[tokio::test]
async fn an_export_goes_after_the_days_of_its_owners_plan() {
    // ana's is 2 days old, bea has premium, cai's failed long ago, dan's is still being made.
    let first = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 2;
        INSERT INTO export_jobs (user_id, queued_at, finished, error, completed_at) VALUES
            (1, now() - interval '9 days', true, NULL, now() - interval '2 days'),
            (2, now() - interval '9 days', true, NULL, now() - interval '2 days'),
            (3, now() - interval '9 days', true, 'broken', NULL),
            (4, now() - interval '9 days', false, NULL, NULL);";
    let bench = Bench::new(nobody(), first).await;
    let exports = bench.app.settings.media_dir.join("exports");
    std::fs::create_dir_all(&exports).expect("a folder");
    for user in 1..=2 {
        std::fs::write(exports.join(format!("{user}.7z")), b"x").expect("an export");
    }
    let turn = bench.turn("export_cleanup").await;
    assert_eq!(turn, "ok: 2 exports purged, 0 files without one deleted");
    let left = "SELECT user_id::text FROM export_jobs ORDER BY user_id";
    bench.has(left, &["1", "4"]).await;
    assert!(exports.join("1.7z").exists() && !exports.join("2.7z").exists());
    bench.end().await;
}
