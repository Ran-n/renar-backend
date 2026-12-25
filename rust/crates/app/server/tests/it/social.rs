/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:14.495711
+ Revised: 	2026/12/25 17:08:54.017617
*/

//! What the recorded contract doesn't show of this area: who is hidden from whom, requests at the
//! same moment, someone else's things and the live events.

use chrono::Utc;
use renar_model_auth::access_token;
use serde_json::Value;

use crate::around::nobody;
use crate::running::{Answer, KEY, Running};

mod events;
mod hidden;
mod races;
mod threads;

/// Accounts of the seed: two ordinary ones, one that is premium and may write reviews, and one
/// that is suspended.
const PLAIN: i32 = 1;
const FULL: i32 = 2;
const OTHER: i32 = 3;
const SUSPENDED: i32 = 4;
/// A film and a series with one episode that the catalogue knows.
const TITLES: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, runtime_minutes,
        total_episodes, poster_url, created_at, updated_at)
    VALUES (1, 'film', 5, 'The Amber Tide', 100, NULL, NULL, now(), now()),
        (2, 'tv_show', 6, 'Larkhollow', 30, 10, NULL, now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO episodes (title_id, season, episode_number, runtime_minutes, updated_at)
    VALUES (2, 1, 1, 45, now());";

/// A server with those titles.
async fn server() -> Running {
    Running::beside(nobody(), TITLES).await
}

fn token(user: i32) -> String {
    access_token(user, KEY, (Utc::now(), 5))
}

fn read(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).expect("JSON")
}

/// Asks as an account and gives the status with the body, null when there is none.
async fn ask(server: &Running, user: i32, (call, body): (&str, &str)) -> (u16, Value) {
    let answer = server.ask(call, &token(user), body).await;
    let body = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    (answer.status, body)
}

/// The same for a request without a body.
async fn status(server: &Running, user: i32, call: &str) -> u16 {
    ask(server, user, (call, "")).await.0
}

/// A field of every item of a list.
fn each(list: &Value, field: &str) -> Vec<Value> {
    let list = list.as_array().expect("a list");
    list.iter().map(|item| item[field].clone()).collect()
}

/// Writes a comment on the film and gives its number.
async fn comment(server: &Running, user: i32, parent: Option<i64>) -> i64 {
    let parent = parent.map_or("null".to_owned(), |parent| parent.to_string());
    let body = format!(
        r#"{{"media_type": "film", "title_id": 1, "text": "from {user}", "parent_id": {parent}}}"#
    );
    let (status, comment) = ask(server, user, ("POST /comments", &body)).await;
    assert_eq!(status, 201, "{comment}");
    comment["id"].as_i64().expect("a number")
}
