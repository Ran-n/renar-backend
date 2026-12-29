/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.291070
+ Revised: 	2026/12/29 17:07:24.835141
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
    ("GET /admin/users", Open::Both),
    ("GET /admin/users/999", Open::Both),
    ("GET /admin/users/999/endpoints", Open::Both),
    ("GET /admin/users/999/library", Open::Both),
    ("POST /admin/users/999/cancel-deletion", Open::Both),
    ("POST /admin/users/999/verify", Open::Both),
    ("POST /admin/users/999/unverify", Open::Both),
    ("POST /admin/users/999/verify/deny", Open::Both),
    ("POST /admin/users/999/reset-login-limit", Open::Both),
    ("POST /admin/users/999/reset-onboarding", Open::Both),
    ("POST /admin/users/999/ban", Open::Both),
    ("POST /admin/users/999/unban", Open::Both),
    ("POST /admin/users/999/whitelist-review", Open::Both),
    ("POST /admin/users/999/unwhitelist-review", Open::Both),
    ("GET /admin/comments", Open::Both),
    ("POST /admin/comments/999/delete", Open::Both),
    ("POST /admin/comments/999/dismiss-reports", Open::Both),
    ("GET /admin/decisions", Open::Both),
    ("POST /admin/decisions/999/resend", Open::Both),
    ("GET /admin/reported-reviews", Open::Both),
    ("POST /admin/reported-reviews/999/delete", Open::Both),
    ("POST /admin/reported-reviews/999/dismiss", Open::Both),
    ("GET /admin/reported-users", Open::Both),
    ("POST /admin/reported-users/999/dismiss", Open::Both),
    ("POST /admin/users/999/premium", Open::Admins),
    ("POST /admin/users/999/premium/revoke", Open::Admins),
    ("POST /admin/users/999/edit", Open::Admins),
    ("POST /admin/users/999/password", Open::Admins),
    ("POST /admin/users/999/delete", Open::Admins),
    ("GET /admin/bans", Open::Admins),
    ("POST /admin/bans/999/delete", Open::Admins),
    ("GET /admin/settings", Open::Admins),
    ("POST /admin/settings", Open::Admins),
    ("GET /admin/invites", Open::Admins),
    ("POST /admin/invites/create", Open::Admins),
    ("POST /admin/invites/999/revoke", Open::Admins),
    ("POST /admin/invites/999/restore", Open::Admins),
    ("POST /admin/invites/999/restore-expiry", Open::Admins),
    ("POST /admin/invites/999/reset-uses", Open::Admins),
    ("POST /admin/invites/999/delete", Open::Admins),
    ("GET /admin/leaks", Open::Admins),
    ("POST /admin/leaks/add", Open::Admins),
    ("POST /admin/leaks/999/1/1/open", Open::Admins),
    ("POST /admin/leaks/999/1/1/refuse", Open::Admins),
    ("GET /admin/periodic-tasks", Open::Admins),
    ("POST /admin/periodic-tasks/toggle", Open::Admins),
    ("POST /admin/periodic-tasks/interval", Open::Admins),
    ("GET /admin/premium", Open::Admins),
    ("POST /admin/premium/toggle", Open::Admins),
    ("GET /admin/legal-notices", Open::Admins),
    ("POST /admin/legal-notices/send", Open::Admins),
    ("GET /admin/usage", Open::Admins),
    ("GET /admin/usage/endpoint", Open::Admins),
    ("GET /admin/app-releases", Open::Admins),
    ("POST /admin/app-releases", Open::Admins),
    ("POST /admin/app-releases/999/delete", Open::Admins),
    ("GET /admin/update", Open::Admins),
    ("GET /admin/update/status", Open::Admins),
    ("POST /admin/update", Open::Admins),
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
