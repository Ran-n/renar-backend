/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 20:01:07.065117
+ Revised: 	2026/12/28 13:19:17.461862
*/

//! An account that changes while a request about it is under way. The test holds its row, waits
//! until the request waits for it, and lets go: no luck and no pauses are needed.

use std::time::Duration;

use chrono::Utc;
use renar_model_auth::{access_token, current_code};
use renar_platform_database::social::{NewComment, ThreadRoot};
use renar_platform_database::{Database, Work};
use renar_test_database::TestSchema;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::accounts::Letters;
use crate::around::nobody;
use crate::running::{Answer, KEY, Running, settings};

const PASSWORD: &str = "correct horse 1";
const PLAIN: i32 = 1;
const FRESH: i32 = 5;

/// A second hand on the database.
pub fn beside(schema: &TestSchema) -> Database {
    let settings = settings(schema, std::path::Path::new("."), &[]);
    Database::new(&settings.database_url, settings.database_limits).expect("an address")
}

/// Waits until a request waits for a row of an account, or of its authenticator.
async fn until_one_waits(schema: &TestSchema) {
    until_one_waits_for(schema, "'users'::regclass, 'user_authenticators'::regclass").await;
}

/// Waits until somebody waits for a row of these tables.
pub async fn until_one_waits_for(schema: &TestSchema, tables: &str) {
    let waiting = format!(
        "SELECT count(*)::text FROM pg_locks WHERE locktype = 'tuple' AND relation IN ({tables})"
    );
    for _ in 0..1000 {
        if schema.lines(&waiting).await != ["0"] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody waits for a row of {tables}");
}

/// Waits until somebody who has to do with a table waits for a row.
pub async fn until_it_waits_for(schema: &TestSchema, table: &str) {
    let waiting = format!(
        "SELECT (count(*) > 0)::text FROM pg_locks AS at JOIN pg_locks AS wanted USING (pid)
        WHERE at.relation = '{table}'::regclass AND NOT wanted.granted"
    );
    for _ in 0..1000 {
        if schema.lines(&waiting).await == ["true"] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody waits for a row of {table}");
}

/// Waits until two requests wait for the account. The first has the row's lock for whoever waits, and
/// the second waits for that.
pub async fn until_two_wait(schema: &TestSchema) {
    let waiting = "SELECT count(*)::text FROM pg_locks WHERE locktype = 'tuple'
        AND relation = 'users'::regclass";
    for _ in 0..1000 {
        if schema.lines(waiting).await == ["2"] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no two wait for the account");
}

/// The answer to a request that meets `change` half done: it began before, and has to wait for it.
pub async fn during(
    server: &Running,
    change: Work,
    request: impl Future<Output = Answer>,
) -> Answer {
    let commit = async {
        until_one_waits(&server.schema).await;
        change.commit().await.expect("the change is made");
    };
    tokio::join!(request, commit).0
}

fn detail(answer: &Answer) -> (u16, Value) {
    let told: Value = serde_json::from_slice(&answer.body).expect("JSON");
    (answer.status, told["detail"].clone())
}

/// A session that was just used: its next request doesn't write that down, which would wait for
/// the account before the route does.
async fn session(server: &Running, id: i32) -> String {
    let token = access_token(id, KEY, (Utc::now(), 5));
    assert_eq!(server.ask("GET /auth/me", &token, "").await.status, 200);
    token
}

pub async fn login_as(server: &Running, name: &str) -> Answer {
    let form = format!("username={name}&password=correct+horse+1");
    let length = form.len();
    let request = format!(
        "POST /auth/login HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {length}\r\n\r\n{form}"
    );
    server.send(request.as_bytes()).await
}

#[tokio::test]
async fn the_old_password_opens_nothing_once_it_is_changed() {
    let server = Running::new("", &[]).await;
    let database = beside(&server.schema);
    let mut change = database.begin().await.expect("a connection");
    let changed = change.change_password(PLAIN, "another").await;
    changed.expect("a new password");
    let answer = during(&server, change, login_as(&server, "seed_plain")).await;
    assert_eq!(
        detail(&answer),
        (401, json!("Incorrect username or password"))
    );
    let logins = "SELECT count(*)::text FROM login_events";
    assert_eq!(server.schema.lines(logins).await, ["0"]);
    database.close().await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_session_begun_while_the_password_change_waits_ends_with_it() {
    let server = Running::new("", &[]).await;
    let database = beside(&server.schema);
    let token = session(&server, PLAIN).await;
    let mut sign_in = database.begin().await.expect("a connection");
    let account = sign_in.lock_account(PLAIN).await.expect("it is read");
    let hash = account.expect("an account").password_hash;
    let form = json!({"current_password": PASSWORD, "new_password": "correct horse 2"});
    let form = form.to_string();
    let change = server.ask("POST /auth/change_password", &token, &form);
    let finish = async {
        until_one_waits(&server.schema).await;
        let now = Utc::now();
        let entered = sign_in.record_login((PLAIN, &hash), now).await;
        assert!(entered.expect("it is written"), "the password still fits");
        sign_in.commit().await.expect("it is kept");
        access_token(PLAIN, KEY, (now, 5))
    };
    let (changed, old) = tokio::join!(change, finish);
    let changed: Value = serde_json::from_slice(&changed.body).expect("JSON");
    let new = changed["access_token"].as_str().expect("a session");
    assert_eq!(server.ask("GET /auth/me", new, "").await.status, 200);
    let refused = server.ask("GET /auth/me", &old, "").await;
    assert_eq!(detail(&refused), (401, json!("Invalid or expired token")));
    database.close().await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_address_confirmed_meanwhile_isnt_replaced() {
    let server = Running::new("", &[]).await;
    let database = beside(&server.schema);
    let form = json!({"username": "seed_fresh", "password": PASSWORD, "email": "new@example.org"});
    let (form, token) = (form.to_string(), session(&server, FRESH).await);
    let calls = [
        ("POST /auth/change-unconfirmed-email", ""),
        ("POST /auth/change-unconfirmed-email-session", &token),
    ];
    for (call, token) in calls {
        let undo = "UPDATE users SET email_confirmed = false WHERE id = 5";
        server.schema.run(undo).await;
        let mut change = database.begin().await.expect("a connection");
        change.confirm_email(FRESH).await.expect("it is confirmed");
        let answer = during(&server, change, server.ask(call, token, &form)).await;
        let told = "Email already confirmed — use the profile email-change flow instead";
        assert_eq!(detail(&answer), (400, json!(told)), "{call}");
    }
    let address = "SELECT email || ' ' || email_confirmed FROM users WHERE id = 5";
    assert_eq!(
        server.schema.lines(address).await,
        ["seed_fresh@example.com true"]
    );
    database.close().await;
    server.stop().await.remove().await;
}

/// Takes the move to the second address its whole way.
async fn finish_the_move(server: &Running, letters: &Letters) {
    let token = session(server, PLAIN).await;
    let resend = "POST /auth/resend-confirmation-session";
    assert_eq!(server.ask(resend, &token, "").await.status, 204);
    for (to, status) in [
        ("seed_plain@example.com", "change_pending_new_email"),
        ("second@example.org", "confirmed"),
    ] {
        let (address, code) = letters.last();
        assert_eq!(address, to);
        let code = json!({ "code": code }).to_string();
        let answer = server
            .ask("POST /auth/confirm-email-session", &token, &code)
            .await;
        let told: Value = serde_json::from_slice(&answer.body).expect("JSON");
        assert_eq!(told, json!({ "status": status }));
    }
}

/// The present address agrees to one move while the owner asks for another: neither the first new
/// address nor its code may end the second.
#[tokio::test]
async fn a_code_moves_the_account_to_no_other_address() {
    let letters = Letters::default();
    let outside = renar_api_shared::Outside {
        mailer: std::sync::Arc::new(letters.clone()),
        ..nobody()
    };
    let server = Running::beside(outside, "").await;
    let database = beside(&server.schema);
    let token = session(&server, PLAIN).await;
    let first = json!({ "email": "first@example.org" }).to_string();
    assert_eq!(
        server
            .ask("PATCH /auth/profile", &token, &first)
            .await
            .status,
        200
    );
    let (to, code) = letters.last();
    assert_eq!(to, "seed_plain@example.com");
    let mut change = database.begin().await.expect("a connection");
    let pending = change.set_pending_email(PLAIN, Some("second@example.org"));
    pending.await.expect("another address");
    let both = ["change_authorize", "change_confirm"];
    change.void_codes(PLAIN, &both).await.expect("no codes");
    let code = json!({ "code": code }).to_string();
    let confirm = server.ask("POST /auth/confirm-email-session", &token, &code);
    let answer = during(&server, change, confirm).await;
    assert_eq!(detail(&answer), (400, json!("No confirmation is pending")));
    assert_eq!(
        letters.last().0,
        "seed_plain@example.com",
        "a letter went out"
    );
    finish_the_move(&server, &letters).await;
    let address = "SELECT email FROM users WHERE id = 1";
    assert_eq!(server.schema.lines(address).await, ["second@example.org"]);
    database.close().await;
    server.stop().await.remove().await;
}

/// Takes a secret with this token and confirms it, while the password of the account is changed.
async fn enrol(server: &Running, (id, token): (i32, &str)) -> Answer {
    let proof = json!({ "current_password": PASSWORD }).to_string();
    let begun = server
        .ask("POST /auth/authenticator/begin", token, &proof)
        .await;
    let begun: Value = serde_json::from_slice(&begun.body).expect("JSON");
    let secret = begun["secret"].as_str().expect("a secret");
    let code = current_code(secret, Utc::now()).expect("a code");
    let database = beside(&server.schema);
    let mut change = database.begin().await.expect("a connection");
    let changed = change.change_password(id, "another").await;
    changed.expect("a new password");
    let code = json!({ "code": code }).to_string();
    let confirm = server.ask("POST /auth/authenticator/confirm", token, &code);
    let answer = during(server, change, confirm).await;
    database.close().await;
    answer
}

/// Whoever proved the old password puts no authenticator on the account of the new one.
#[tokio::test]
async fn no_authenticator_is_set_up_with_the_password_before() {
    let server = Running::new("", &[]).await;
    let session = session(&server, PLAIN).await;
    let wrong = (401, json!("Incorrect username or password"));
    assert_eq!(detail(&enrol(&server, (PLAIN, &session)).await), wrong);
    let first = login_as(&server, "seed_role").await;
    let first: Value = serde_json::from_slice(&first.body).expect("JSON");
    let challenge = first["challenge"].as_str().expect("a challenge");
    let expired = (401, json!("This sign-in has expired; sign in again"));
    assert_eq!(detail(&enrol(&server, (10, challenge)).await), expired);
    let on = "SELECT user_id::text FROM user_authenticators WHERE secret_enc IS NOT NULL
        AND user_id IN (1, 10)";
    assert!(server.schema.lines(on).await.is_empty());
    server.stop().await.remove().await;
}

/// An import has rows of the account it hasn't committed while it asks a catalogue: its owner signs
/// in and changes the password meanwhile, and doesn't wait for it.
#[tokio::test]
async fn a_row_that_only_points_at_the_account_holds_nobody_up() {
    let title = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (900, 'film', 'Salt Roads', now(), now())";
    let server = Running::new(title, &[]).await;
    let database = beside(&server.schema);
    let mut import = database.begin().await.expect("a connection");
    let place = ThreadRoot::Starts {
        title_id: 900,
        episode: None,
    };
    let comment = NewComment {
        user_id: PLAIN,
        place,
        text: "not committed yet",
    };
    import.add_comment(&comment).await.expect("a comment");
    let signed_in = timeout(Duration::from_secs(5), login_as(&server, "seed_plain")).await;
    assert_eq!(signed_in.expect("it waits for the import").status, 200);
    let token = session(&server, PLAIN).await;
    let form = json!({"current_password": PASSWORD, "new_password": "correct horse 2"});
    let form = form.to_string();
    let change = server.ask("POST /auth/change_password", &token, &form);
    let changed = timeout(Duration::from_secs(5), change).await;
    assert_eq!(changed.expect("it waits for the import").status, 200);
    drop(import);
    database.close().await;
    server.stop().await.remove().await;
}
