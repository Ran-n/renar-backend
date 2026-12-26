/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.123045
+ Revised: 	2026/12/26 01:26:07.726043
*/

//! Who has a role in the panel, and what ends with it.

use renar_server::prepare_with;

use super::super::bench::Bench;
use super::{NOBODY_THERE, done, misused, nobody_is_called_that, refused, run, told};
use crate::around::nobody;
use crate::panel::browser::{Browser, header, server};
use crate::running::settings;

const ROLES: &str = "SELECT username || ' ' || role FROM admin_accounts
    JOIN users ON users.id = user_id ORDER BY user_id";
const LAST: &str = "it is the last admin account; grant another admin first";

#[tokio::test]
async fn a_role_is_given_changed_and_taken_away() {
    let bench = Bench::new(nobody(), "").await;
    for (line, said) in [
        ("admin-grant Ana admin", "Ana: granted admin"),
        ("admin-grant ana admin", "ana already has the admin role"),
        ("admin-grant bea moderator", "bea: granted moderator"),
        ("admin-grant bea admin", "bea: changed moderator to admin"),
        (
            "admin-grant ana moderator",
            "ana: changed admin to moderator",
        ),
    ] {
        assert_eq!(run(&bench, line).await, done!(said), "{line}");
    }
    bench.has(ROLES, &["ana moderator", "bea admin"]).await;
    let phone = "INSERT INTO admin_devices (user_id, name, public_key, created_at)
        VALUES (1, 'phone', 'k', now())";
    bench.schema.run(phone).await;
    let said = run(&bench, "admin-revoke ana").await;
    assert_eq!(said, done!("ana: revoked moderator"));
    bench.has(ROLES, &["bea admin"]).await;
    bench.has("SELECT name FROM admin_devices", &[]).await;
    let said = run(&bench, "admin-revoke ana").await;
    assert_eq!(said, refused("ana has no admin role"));
    bench.end().await;
}

#[tokio::test]
async fn an_admin_is_always_left() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at)
        VALUES (1, 'admin', now()), (2, 'moderator', now())";
    let bench = Bench::new(nobody(), first).await;
    for line in ["admin-revoke ana", "admin-grant ana moderator"] {
        let why = format!("ana: {LAST}");
        assert_eq!(run(&bench, line).await, refused(&why), "{line}");
    }
    let said = run(&bench, "admin-grant ana admin").await;
    assert_eq!(said, done!("ana already has the admin role"));
    bench.has(ROLES, &["ana admin", "bea moderator"]).await;
    bench.end().await;
}

#[tokio::test]
async fn of_two_admins_taken_away_at_once_one_stays() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at)
        VALUES (1, 'admin', now()), (2, 'admin', now())";
    for (one, two) in [
        ("admin-revoke ana", "admin-revoke bea"),
        ("admin-revoke bea", "admin-grant ana moderator"),
        ("user-delete ana --yes", "admin-revoke bea"),
    ] {
        let bench = Bench::new(nobody(), first).await;
        let (one, two) = tokio::join!(run(&bench, one), run(&bench, two));
        assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
        let left = "SELECT count(*)::text FROM admin_accounts JOIN users ON users.id = user_id
            WHERE role = 'admin' AND NOT banned";
        bench.has(left, &["1"]).await;
        bench.end().await;
    }
}

#[tokio::test]
async fn a_banned_admin_is_none_that_is_left() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at)
        VALUES (1, 'admin', now()), (2, 'admin', now())";
    let bench = Bench::new(nobody(), first).await;
    let ban = run(&bench, "user-ban bea --reason spam").await;
    assert_eq!(ban, done!("Banned 'bea' (id 2)."));
    let last = "ana: it is the last admin account; grant another admin first";
    let ban = run(&bench, "user-ban ana --reason spam").await;
    assert_eq!(ban, refused(last));
    for line in [
        "admin-revoke ana",
        "admin-grant ana moderator",
        "user-delete ana --yes",
    ] {
        assert_eq!(run(&bench, line).await, refused(last), "{line}");
    }
    let revoked = run(&bench, "admin-revoke bea").await;
    assert_eq!(revoked, done!("bea: revoked admin"));
    bench.has(ROLES, &["ana admin"]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_role_needs_an_account_that_can_have_it() {
    let first = "UPDATE users SET banned = id = 1,
        deletion_requested_at = CASE WHEN id = 2 THEN now() END";
    let bench = Bench::new(nobody(), first).await;
    let said = run(&bench, "admin-grant ana admin").await;
    assert_eq!(said, refused("ana is banned"));
    let said = run(&bench, "admin-grant bea admin").await;
    assert_eq!(said, refused("bea is pending deletion"));
    let lines = [
        "admin-grant nobody admin",
        "admin-revoke nobody",
        "admin-reset-totp nobody",
    ];
    nobody_is_called_that(&bench, &lines).await;
    let wrong = [
        "admin-grant cai",
        "admin-grant cai owner",
        "admin-revoke",
        "admin-list all",
        "admin-reset-totp",
    ];
    misused(&bench, &wrong).await;
    bench.has(ROLES, &[]).await;
    // Taking one away from an account that is banned is fine.
    let roles = "INSERT INTO admin_accounts (user_id, role, granted_at)
        VALUES (1, 'moderator', now())";
    bench.schema.run(roles).await;
    let said = run(&bench, "admin-revoke ana").await;
    assert_eq!(said, done!("ana: revoked moderator"));
    bench.end().await;
}

#[tokio::test]
async fn admins_are_listed_first_and_then_by_name() {
    let bench = Bench::new(nobody(), "").await;
    let none = "No account has an admin role. Grant one with: admin-grant <username> admin";
    assert_eq!(run(&bench, "admin-list").await, done!(none));
    let some = "UPDATE users SET username = 'barbara' WHERE id = 2;
        INSERT INTO admin_accounts (user_id, role, granted_at) VALUES
            (1, 'moderator', '2026-01-02 03:04Z'), (3, 'admin', '2026-01-02 03:04Z'),
            (2, 'admin', '2026-01-02 03:04Z')";
    bench.schema.run(some).await;
    let expected = "barbara  admin      since 2026-01-02 03:04 UTC\n\
        cai      admin      since 2026-01-02 03:04 UTC\n\
        ana      moderator  since 2026-01-02 03:04 UTC";
    assert_eq!(run(&bench, "admin-list").await, done!(expected));
    bench.end().await;
}

#[tokio::test]
async fn an_authenticator_is_forgotten_with_its_codes() {
    let first = "INSERT INTO user_authenticators
            (user_id, secret_enc, pending_secret_enc, version, last_step)
        VALUES (1, 'sealed', NULL, 4, 9), (2, NULL, 'pending', 0, NULL), (3, NULL, NULL, 7, NULL);
        INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES (1, 'h');";
    let bench = Bench::new(nobody(), first).await;
    for name in ["ana", "bea"] {
        let said = run(&bench, &format!("admin-reset-totp {name}")).await;
        let cleared = "authenticator cleared; it is set up again at the next sign-in";
        assert_eq!(said, done!(&format!("{name}: {cleared}")));
    }
    for name in ["ana", "cai", "dan"] {
        let said = run(&bench, &format!("admin-reset-totp {name}")).await;
        let none = format!("{name} has no authenticator and no paired phone");
        assert_eq!(said, refused(&none));
    }
    let left = "SELECT concat_ws(' ', user_id, version, coalesce(secret_enc, pending_secret_enc)
        IS NULL, last_step) FROM user_authenticators ORDER BY user_id";
    bench.has(left, &["1 5 t", "2 1 t", "3 7 t"]).await;
    bench
        .has("SELECT code_hash FROM authenticator_recovery_codes", &[])
        .await;
    bench.end().await;
}

/// The lost phone may be one that opens the panel by itself, with an authenticator beside it or
/// without.
#[tokio::test]
async fn a_lost_phone_opens_the_panel_no_more() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at)
            VALUES (1, 'admin', now()), (2, 'admin', now());
        INSERT INTO admin_devices (user_id, name, public_key, created_at)
            VALUES (1, 'one', 'k', now()), (1, 'two', 'k', now()), (2, 'another''s', 'k', now());
        INSERT INTO user_authenticators (user_id, secret_enc, version) VALUES (1, 'sealed', 4);";
    let bench = Bench::new(nobody(), first).await;
    let cleared = "ana: authenticator cleared; it is set up again at the next sign-in; \
        paired phones removed: 2";
    let said = run(&bench, "admin-reset-totp ana").await;
    assert_eq!(said, done!(cleared));
    let phones = "SELECT name FROM admin_devices";
    bench.has(phones, &["another's"]).await;
    let said = run(&bench, "admin-reset-totp bea").await;
    assert_eq!(said, done!("bea: paired phones removed: 1"));
    bench.has(phones, &[]).await;
    bench.end().await;
}

/// The command is another program than the server, which has to notice by itself.
#[tokio::test]
async fn an_open_session_of_the_panel_ends_with_what_opened_it() {
    for line in [
        "admin-reset-totp seed_code",
        "admin-revoke seed_code",
        "admin-grant seed_code moderator",
        "user-password seed_code --generate-password",
    ] {
        let server = server("").await;
        let app = settings(&server.schema, &server.folder, &[]);
        let app = prepare_with(app, nobody()).await.expect("a second program");
        let other = ["admin-grant", "seed_plain", "admin"];
        assert!(told(&app, NOBODY_THERE, &other).await.is_ok());
        let browser = Browser::admin(&server).await;
        assert_eq!(browser.get("/admin/users").await.status, 200);
        let words: Vec<&str> = line.split(' ').collect();
        let said = told(&app, NOBODY_THERE, &words).await;
        assert!(said.is_ok(), "{line}: {said:?}");
        let answer = browser.get("/admin/users").await;
        assert_eq!(answer.status, 303, "{line}");
        assert!(header(&answer, "location").starts_with("/admin/login"));
        app.database.close().await;
        server.stop().await.remove().await;
    }
}
