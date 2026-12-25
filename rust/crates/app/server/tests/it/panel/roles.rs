/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.291070
+ Revised: 	2026/12/25 18:05:47.291070
*/

//! What each role may open: every route of the panel is in the table below, kept apart from the
//! server's own on purpose.

use super::browser::text;
use super::{Browser, server};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    /// To moderators too.
    Both,
    /// To admins only.
    Admins,
}

/// With numbers of things that aren't there, so nothing changes.
const ROUTES: &[(&str, Open)] = &[
    ("GET /admin", Open::Both),
    ("GET /admin/", Open::Both),
    ("GET /admin/security", Open::Both),
    ("POST /admin/security/recovery-codes", Open::Both),
    ("GET /admin/devices", Open::Both),
    ("POST /admin/devices/pair-code", Open::Both),
    ("POST /admin/devices/999/remove", Open::Both),
    ("POST /admin/devices/999/acknowledge", Open::Both),
];

/// Every route but the steps of the sign-in, which are open to all.
const STEPS: usize = 10;

#[test]
fn every_route_has_a_rule() {
    assert_eq!(renar_api_panel::routes().len(), ROUTES.len() + STEPS);
}

#[tokio::test]
async fn nobody_opens_anything_signed_out() {
    let server = server("").await;
    let browser = Browser::new(&server);
    for (call, _) in ROUTES {
        let answer = browser.send(call, "", "").await;
        let expected = if call.starts_with("GET") { 303 } else { 401 };
        assert_eq!(answer.status, expected, "{call}");
        if expected == 401 {
            assert!(text(&answer).contains("Session expired"));
        }
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_moderator_opens_only_a_part() {
    let server = server("").await;
    let browser = Browser::moderator(&server).await;
    for (call, open) in ROUTES {
        let answer = browser.send(call, "", "").await;
        let is_refused = answer.status == 403 && text(&answer).contains("Admins only");
        assert_eq!(
            is_refused,
            *open == Open::Admins,
            "{call}: {}",
            answer.status
        );
    }
    let panel = text(&browser.get("/admin").await);
    assert!(panel.contains(">Moderator</span>") && panel.contains("Comment Manager"));
    assert!(!panel.contains("Site Settings") && !panel.contains("Banned IPs"));
    server.stop().await.remove().await;
}
