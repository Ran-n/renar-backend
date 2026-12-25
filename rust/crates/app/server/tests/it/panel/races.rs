/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:54:10.322419
+ Revised: 	2026/12/25 18:54:10.322419
*/

//! Two requests at the same moment, where the second must find what the first left.

use super::browser::{ROLES, fresh_code, text};
use super::{Browser, server};
use crate::around::nobody;
use crate::running::Running;

const STEP: &str = "/admin/login/code";

#[tokio::test]
async fn one_code_lets_one_of_two_in() {
    let server = server("").await;
    let (one, two) = (Browser::new(&server), Browser::new(&server));
    for code in [fresh_code(&server).await, "ABCD-EFGH-JKMN".to_owned()] {
        one.sign_in("seed_code").await;
        two.sign_in("seed_code").await;
        let form = format!("code={code}");
        let (first, second) = tokio::join!(one.post(STEP, &form), two.post(STEP, &form));
        let mut statuses = [first.status, second.status];
        statuses.sort_unstable();
        assert_eq!(statuses, [303, 401], "{code}");
        let in_one = one.get("/admin").await.status == 200;
        assert_ne!(in_one, two.get("/admin").await.status == 200);
        for browser in [&one, &two] {
            browser.post("/admin/logout", "").await;
        }
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn two_admins_who_delete_each_other_leave_one() {
    let server = server("UPDATE admin_accounts SET role = 'admin'").await;
    let one = Browser::admin(&server).await;
    let two = Browser::moderator(&server).await;
    let (first, second) = tokio::join!(
        one.post("/admin/users/10/delete", ""),
        two.post("/admin/users/9/delete", "")
    );
    assert!(first.status < 500 && second.status < 500);
    let left = "SELECT user_id::text FROM admin_accounts WHERE role = 'admin'";
    assert_eq!(server.schema.lines(left).await.len(), 1);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_stolen_session_cant_try_every_code() {
    let watched = [("EXEMPT_IPS", r#"["192.0.2.1"]"#)];
    let server = Running::with((nobody(), ROLES), &watched).await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/security/recovery-codes";
    for _ in 0..5 {
        assert_eq!(browser.post(page, "code=000000").await.status, 401);
    }
    let right = format!("code={}", fresh_code(&server).await);
    let late = browser.post(page, &right).await;
    assert!(late.status == 429 && text(&late).contains("Too many wrong codes"));
    // It is the account that waits: nobody is shut out for it.
    assert_eq!(browser.get("/admin").await.status, 200);
    assert!(
        server
            .schema
            .lines("SELECT 1 FROM strikes")
            .await
            .is_empty()
    );
    server.stop().await.remove().await;
}
