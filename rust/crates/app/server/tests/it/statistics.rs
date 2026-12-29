/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:34.823697
+ Revised: 	2026/12/29 17:07:24.913311
*/

//! What the recorded contract does not show of this area.

mod badges;
mod days;
mod ladder;
mod leaks;
mod premium;
mod releases;
mod shelf;
mod stats;
mod svc;

use chrono::Utc;
use renar_model_auth::access_token;
use serde_json::Value;

use crate::around::nobody;
use crate::running::{Answer, KEY, Running};

/// A server on the recorded accounts and these rows.
async fn server(rows: &str) -> Running {
    Running::beside(nobody(), rows).await
}

/// A session of one of them.
fn token(user: i32) -> String {
    access_token(user, KEY, (Utc::now(), 5))
}

fn read(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).expect("JSON")
}

/// Asks as an account and reads the body of an answer that must be a success.
async fn asked(server: &Running, (call, user): (&str, i32)) -> Value {
    let answer = server.ask(call, &token(user), "").await;
    assert_eq!(answer.status, 200, "{call}: {}", read(&answer));
    read(&answer)
}
