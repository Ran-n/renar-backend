/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:57:57.487758
+ Revised: 	2026/12/28 04:43:55.571652
*/

//! Which sessions end when an account's authenticator or password changes.

use std::time::Duration;

use chrono::{TimeDelta, Utc};
use renar_model_auth::{access_token, current_code};
use renar_platform_database::Work;
use serde_json::{Value, json};

use crate::held::{beside, during, login_as};
use crate::running::{Answer, KEY, Running};

const PASSWORD: &str = "correct horse 1";
const PLAIN: i32 = 1;
const ME: &str = "GET /auth/me";

/// A session from so many minutes ago.
fn session(minutes: i64) -> String {
    let then = Utc::now() - TimeDelta::minutes(minutes);
    access_token(PLAIN, KEY, (then, 60))
}

fn read(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).expect("JSON")
}

/// Turns the authenticator on with this session.
async fn turn_on(server: &Running, token: &str) {
    let proof = json!({ "current_password": PASSWORD }).to_string();
    let route = "POST /auth/authenticator/begin";
    let begun = read(&server.ask(route, token, &proof).await);
    let secret = begun["secret"].as_str().expect("a secret");
    let code = current_code(secret, Utc::now()).expect("a code");
    let code = json!({ "code": code }).to_string();
    let confirm = "POST /auth/authenticator/confirm";
    let done = server.ask(confirm, token, &code).await;
    assert_eq!(done.status, 200, "{}", read(&done));
}

async fn status(server: &Running, token: &str) -> u16 {
    server.ask(ME, token, "").await.status
}

/// The app that turned it on knows of no new token, and goes on with the one it has.
#[tokio::test]
async fn an_authenticator_ends_every_session_but_the_one_that_turned_it_on() {
    let server = Running::new("", &[]).await;
    let (own, other) = (session(10), session(5));
    assert_eq!(
        (status(&server, &own).await, status(&server, &other).await),
        (200, 200)
    );
    turn_on(&server, &own).await;
    let refused = server.ask(ME, &other, "").await;
    let told = json!({ "detail": "Invalid or expired token" });
    assert_eq!((refused.status, read(&refused)), (401, told));
    assert_eq!(status(&server, &own).await, 200);
    // A second later than the change, as whoever signs in with a code would be.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(status(&server, &session(0)).await, 200);
    // Turning it off brings none back.
    let off = "UPDATE user_authenticators SET secret_enc = NULL, version = version + 1
        WHERE user_id = 1";
    server.schema.run(off).await;
    assert_eq!(status(&server, &other).await, 401);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_password_change_ends_the_session_that_turned_an_authenticator_on() {
    let server = Running::new("", &[]).await;
    let own = session(10);
    turn_on(&server, &own).await;
    let database = beside(&server.schema);
    let mut change = database.begin().await.expect("a connection");
    let changed = change.change_password(PLAIN, "another").await;
    changed.expect("a new password");
    change.commit().await.expect("it is changed");
    assert_eq!(status(&server, &own).await, 401);
    database.close().await;
    server.stop().await.remove().await;
}

/// Turns the authenticator on in a transaction that a request then has to wait for.
async fn turning_on(change: &mut Work) {
    let account = change.lock_account(PLAIN).await.expect("it is read");
    account.expect("an account");
    change
        .begin_setup(PLAIN, b"sealed")
        .await
        .expect("a secret");
    change.finish_setup(PLAIN, 1).await.expect("it is on");
}

/// It showed no code, and its session would be newer than the authenticator.
#[tokio::test]
async fn a_sign_in_under_way_doesnt_pass_an_authenticator_by() {
    let server = Running::new("", &[]).await;
    let database = beside(&server.schema);
    let mut change = database.begin().await.expect("a connection");
    turning_on(&mut change).await;
    let answer = during(&server, change, login_as(&server, "seed_plain")).await;
    assert_eq!(answer.status, 401, "{}", read(&answer));
    database.close().await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_password_change_under_way_doesnt_pass_an_authenticator_by() {
    let server = Running::new("", &[]).await;
    let database = beside(&server.schema);
    let own = access_token(PLAIN, KEY, (Utc::now(), 5));
    assert_eq!(status(&server, &own).await, 200);
    let mut change = database.begin().await.expect("a connection");
    turning_on(&mut change).await;
    let form = json!({"current_password": PASSWORD, "new_password": "correct horse 2"});
    let form = form.to_string();
    let asked = server.ask("POST /auth/change_password", &own, &form);
    let answer = during(&server, change, asked).await;
    assert_eq!(answer.status, 401, "{}", read(&answer));
    database.close().await;
    server.stop().await.remove().await;
}
