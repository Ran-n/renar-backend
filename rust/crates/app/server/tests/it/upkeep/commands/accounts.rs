/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:01.954719
+ Revised: 	2026/12/27 21:29:39.263762
*/

//! Accounts: making them, changing them and deleting them.

use renar_model_auth::password_fits;
use renar_upkeep::commands::{Console, Refusal, Said};

use super::super::bench::Bench;
use super::{NOBODY_THERE, at, done, misused, nobody_is_called_that, refused, run, typing};
use crate::around::nobody;
use crate::panel::heard::Heard;
use crate::panel::post::Post;

const PASSWORD: &str = "a-long-enough-one";

/// A script that sends this line.
macro_rules! piping {
    ($text:literal) => {
        Console {
            read_line: || Ok($text.to_owned()),
            ..NOBODY_THERE
        }
    };
}

/// A script that sends [`PASSWORD`].
const PIPED: Console = piping!("a-long-enough-one\r\n");

async fn opens(bench: &Bench, name: &str, password: &str) -> bool {
    let hash = format!("SELECT password_hash FROM users WHERE username = '{name}'");
    password_fits(password, &bench.schema.lines(&hash).await[0])
}

/// The password that a command made and showed.
fn shown(said: Said) -> String {
    let said = said.expect("it is done");
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[2], "Save it now: it is not shown again.");
    let (what, made) = lines[1].split_once(": ").expect("the password");
    assert_eq!(what, "Password");
    assert_eq!(made.len(), 24);
    made.to_owned()
}

#[tokio::test]
async fn an_account_is_made_though_nobody_may_sign_up() {
    let bench = Bench::new(nobody(), "").await;
    let closed = "UPDATE site_settings SET registration_open = false, invite_only = true";
    bench.schema.run(closed).await;
    let (heard, _guard) = Heard::listen();
    let said = at(&bench, PIPED, "user-create Nora Nora@Example.com").await;
    assert_eq!(said, done!("Created account 'Nora' (id 101)."));
    let made = "SELECT concat_ws(' ', username, username_key, email, email_confirmed,
        email_confirmation_bypassed, terms_accepted_at IS NULL) FROM users WHERE id > 100";
    bench.has(made, &["Nora nora nora@example.com t t t"]).await;
    assert!(
        opens(&bench, "Nora", PASSWORD).await,
        "without the line's end"
    );
    assert_eq!(heard.with("admin=shell created user id=101").len(), 1);
    heard.keeps(&[PASSWORD, "example.com"]);
    bench.end().await;
}

#[tokio::test]
async fn a_made_password_is_shown_once_and_works() {
    let bench = Bench::new(nobody(), "").await;
    let (heard, _guard) = Heard::listen();
    let line = "user-create nora nora@example.com --generate-password";
    let made = shown(run(&bench, line).await);
    assert!(opens(&bench, "nora", &made).await);
    let other = shown(run(&bench, "user-password --generate-password ANA").await);
    assert!(opens(&bench, "ana", &other).await && other != made);
    heard.keeps(&[&made, &other]);
    bench.end().await;
}

#[tokio::test]
async fn an_account_the_form_would_refuse_is_not_made() {
    let bench = Bench::new(nobody(), "").await;
    for (line, why) in [
        (
            "ab x@example.com",
            "username: String should have at least 3 characters",
        ),
        (
            "a@b x@example.com",
            "username: Value error, Username must not contain @",
        ),
        ("ANA x@example.com", TAKEN),
        ("nora ANA@example.com", TAKEN),
    ] {
        let said = at(&bench, PIPED, &format!("user-create {line}")).await;
        assert_eq!(said, refused(why), "{line}");
    }
    let said = at(&bench, PIPED, "user-create nora nowhere").await;
    let Err(Refusal::Refused(why)) = said else {
        panic!("{said:?}");
    };
    assert!(
        why.starts_with("email: value is not a valid email address: "),
        "{why}"
    );
    let line = "user-create nora nora@example.com";
    let short = at(&bench, piping!("short\n"), line).await;
    let why = "password: String should have at least 8 characters";
    assert_eq!(short, refused(why));
    let long = piping!("éééééééééééééééééééééééééééééééééééééééé\n");
    let why = "password: Value error, Password must be at most 72 bytes";
    assert_eq!(at(&bench, long, line).await, refused(why));
    misused(
        &bench,
        &["user-create nora", "user-create", "user-create a b c"],
    )
    .await;
    bench.has("SELECT count(*)::text FROM users", &["4"]).await;
    bench.end().await;
}

const TAKEN: &str = "username or email already taken (or the username was released too recently)";

/// The server's own memory of the settings isn't there for a command: it has to read them.
#[tokio::test]
async fn a_released_name_is_held_as_long_as_the_site_says_now() {
    let bench = Bench::new(nobody(), "").await;
    let gone = "INSERT INTO released_usernames (username, username_key, released_at)
        VALUES ('nora', 'nora', now() - interval '3 days')";
    bench.schema.run(gone).await;
    let line = "user-create nora nora@example.com";
    assert_eq!(at(&bench, PIPED, line).await, refused(TAKEN));
    let rename = "user-edit ana --username nora";
    assert_eq!(run(&bench, rename).await, refused("Username already taken"));
    let sooner = "UPDATE site_settings SET username_cooldown_days = 2";
    bench.schema.run(sooner).await;
    assert!(at(&bench, PIPED, line).await.is_ok());
    bench.end().await;
}

#[tokio::test]
async fn a_new_password_signs_everyone_out() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (1, 'admin', now());
        INSERT INTO admin_devices (user_id, name, public_key, created_at)
            VALUES (1, 'phone', 'k', now());";
    let bench = Bench::new(nobody(), first).await;
    let (heard, _guard) = Heard::listen();
    let said = at(&bench, PIPED, "user-password Ana").await;
    assert_eq!(said, done!("Set a new password for 'ana' (id 1)."));
    assert!(opens(&bench, "ana", PASSWORD).await);
    let ended = "SELECT id::text FROM users WHERE password_changed_at IS NOT NULL";
    bench.has(ended, &["1"]).await;
    bench.has("SELECT name FROM admin_devices", &[]).await;
    assert_eq!(
        heard.with("admin=shell reset password for user id=1").len(),
        1
    );
    heard.keeps(&[PASSWORD]);
    bench.end().await;
}

#[tokio::test]
async fn a_password_is_typed_twice_and_never_as_an_argument() {
    let bench = Bench::new(nobody(), "").await;
    let before = "SELECT password_hash FROM users WHERE id = 1";
    let differs = Console {
        is_terminal: true,
        ask_secret: |prompt| Ok(format!("{prompt}-and-more")),
        ..NOBODY_THERE
    };
    let line = "user-password ana";
    let why = "the two passwords differ";
    assert_eq!(at(&bench, differs, line).await, refused(why));
    let short = at(&bench, piping!("short\n"), line).await;
    assert_eq!(short, refused("Password must be 8-72 characters"));
    misused(&bench, &["user-password ana a-long-enough-one"]).await;
    // The name is looked for before anything is typed.
    nobody_is_called_that(&bench, &["user-password nobody"]).await;
    bench.has(before, &["x"]).await;
    let same = Console {
        is_terminal: true,
        ask_secret: |_| Ok("a-long-enough-one".to_owned()),
        ..NOBODY_THERE
    };
    assert!(at(&bench, same, line).await.is_ok());
    assert!(opens(&bench, "ana", PASSWORD).await);
    bench.end().await;
}

const DECIDED: &str = "SELECT concat_ws(' ', username, new_username, action, reason, moderator,
    email_status, note) FROM moderation_decisions ORDER BY id";

#[tokio::test]
async fn a_name_and_an_address_are_changed_and_a_measure_is_told() {
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, "").await;
    let line = "user-edit ana --username Anna --email New@Example.com";
    let now = "Account id 1 is now 'Anna' <new@example.com>.";
    assert_eq!(run(&bench, line).await, done!(now));
    bench.has(DECIDED, &[]).await;
    assert!(post.taken().is_empty(), "a slip put right is no measure");
    let line = "user-edit bea --username quiet --reason harassment --details=rude";
    let now = "Account id 2 is now 'quiet' <bea@example.com>.";
    assert_eq!(run(&bench, line).await, done!(now));
    // Sent by the time the command ends.
    bench
        .has(
            DECIDED,
            &["bea quiet username_reset harassment shell sent rude"],
        )
        .await;
    assert_eq!(post.taken()[0].0, "bea");
    bench.end().await;
}

#[tokio::test]
async fn an_edit_that_cant_be_changes_nothing() {
    let bench = Bench::new(nobody(), "").await;
    for (line, why) in [
        ("--email nope", "Invalid email address"),
        ("--email bea@example.com", "Email already taken"),
        ("--email be\u{430}@example.com", "Email already taken"),
        ("--username BEA", "Username already taken"),
        ("--username a@b", "Username must not contain @"),
        ("--username ab", "Username must be 3-50 characters"),
        ("--username good --email nope", "Invalid email address"),
    ] {
        let said = run(&bench, &format!("user-edit ana {line}")).await;
        assert_eq!(said, refused(why), "{line}");
    }
    let wrong = [
        "user-edit ana",
        "user-edit --username x",
        "user-edit ana --username other --reason no_breach",
        "user-edit ana --username other --reason",
    ];
    misused(&bench, &wrong).await;
    nobody_is_called_that(&bench, &["user-edit nobody --email x@example.com"]).await;
    let ana = "SELECT username || ' ' || email FROM users WHERE id = 1";
    bench.has(ana, &["ana ana@example.com"]).await;
    bench.end().await;
}

#[tokio::test]
async fn an_account_is_deleted_once_its_name_is_typed() {
    let bench = Bench::new(nobody(), "").await;
    let line = "user-delete ANA";
    let why = "no terminal to confirm on; add --yes to run it from a script";
    assert_eq!(run(&bench, line).await, refused(why));
    let why = "the username typed doesn't match; nothing changed";
    assert_eq!(at(&bench, typing!("bea"), line).await, refused(why));
    let left = "SELECT username FROM users ORDER BY id";
    bench.has(left, &["ana", "bea", "cai", "dan"]).await;
    let gone = "Deleted account 'ana' (id 1) and all its data.";
    assert_eq!(at(&bench, typing!("ana"), line).await, done!(gone));
    bench.has(left, &["bea", "cai", "dan"]).await;
    bench.has(DECIDED, &[]).await;
    nobody_is_called_that(&bench, &["user-delete nobody --yes"]).await;
    misused(&bench, &["user-delete", "user-delete bea --yes --reason x"]).await;
    bench.end().await;
}

#[tokio::test]
async fn closing_an_account_is_told_and_never_leaves_the_panel_alone() {
    let first = "INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (1, 'admin', now())";
    let (post, outside) = Post::new();
    let bench = Bench::new(outside, first).await;
    let why = "ana: it is the last admin account; grant another admin first";
    assert_eq!(run(&bench, "user-delete ana --yes").await, refused(why));
    let line = "user-delete bea --yes --reason spam --details bulk";
    let gone = "Deleted account 'bea' (id 2) and all its data.";
    assert_eq!(run(&bench, line).await, done!(gone));
    bench
        .has(DECIDED, &["bea account_closed spam shell sent bulk"])
        .await;
    assert_eq!(post.taken()[0].0, "bea");
    bench.end().await;
}

#[tokio::test]
async fn a_deletion_is_called_off_and_the_welcome_shown_again() {
    let first = "UPDATE users SET deletion_requested_at = now(), has_seen_welcome = true";
    let bench = Bench::new(nobody(), first).await;
    let said = run(&bench, "user-cancel-deletion ana").await;
    assert_eq!(said, done!("'ana' (id 1) is no longer to be deleted."));
    let said = run(&bench, "user-reset-onboarding bea").await;
    let expected = "'bea' (id 2) sees the welcome screens at the next start.";
    assert_eq!(said, done!(expected));
    let state = "SELECT concat_ws(' ', username, deletion_requested_at IS NULL, has_seen_welcome)
        FROM users WHERE id < 3 ORDER BY id";
    bench.has(state, &["ana t t", "bea f f"]).await;
    let lines = [
        "user-cancel-deletion nobody",
        "user-reset-onboarding nobody",
    ];
    nobody_is_called_that(&bench, &lines).await;
    misused(
        &bench,
        &["user-cancel-deletion", "user-reset-onboarding a b"],
    )
    .await;
    bench.end().await;
}

/// Ana holds a title, Bea is banned and unconfirmed, Cai has a role and Dan is leaving.
const HELD: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Salt Roads', now(), now());
    INSERT INTO comments (user_id, title_id, text, created_at) VALUES (1, 1, 'one', now());
    INSERT INTO lists (user_id, name, created_at, updated_at) VALUES (1, 'a', now(), now()),
        (1, 'b', now(), now());
    INSERT INTO login_events (user_id, created_at) VALUES (2, now());
    UPDATE users SET created_at = '2026-01-02', last_active_at = NULL;
    UPDATE users SET last_active_at = '2026-02-03' WHERE id = 1;
    UPDATE users SET banned = true, email_confirmed = false WHERE id = 2;
    UPDATE users SET deletion_requested_at = now() WHERE id = 4;
    INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (3, 'moderator', now());";

#[tokio::test]
async fn accounts_are_listed_with_what_they_hold() {
    let bench = Bench::new(nobody(), HELD).await;
    let all = run(&bench, "user-list").await.expect("the accounts");
    let expected = [
        "    id  username  created     active      titles reviews comments lists logins  flags",
        "     1  ana       2026-01-02  2026-02-03       0       0        1     2      0",
        "     2  bea       2026-01-02  never            0       0        0     0      1  unconfirmed banned",
        "     3  cai       2026-01-02  never            0       0        0     0      0  moderator",
        "     4  dan       2026-01-02  never            0       0        0     0      0  deleting",
    ];
    assert_eq!(all.lines().collect::<Vec<_>>(), expected);
    let unused = run(&bench, "user-list --unused").await.expect("two");
    let unused: Vec<&str> = unused.lines().collect();
    assert_eq!(unused, [expected[0], expected[2], expected[4]]);
    bench
        .schema
        .run("DELETE FROM login_events; DELETE FROM users WHERE id IN (2, 4)")
        .await;
    let none = run(&bench, "user-list --unused").await;
    assert_eq!(none, done!("No unused account."));
    misused(&bench, &["user-list ana"]).await;
    bench.end().await;
}
