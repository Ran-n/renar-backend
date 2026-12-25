/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.989868
+ Revised: 	2026/12/25 15:41:06.678590
*/

//! The test-only routes: states no real route can reach. `tests/contract/README.md` lists them.

mod accounts;
mod authenticator;
mod library;
mod site;

use std::collections::HashMap;
use std::error::Error;

use axum::body::Bytes;
use axum::extract::{Query, Request};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use renar_api_shared::plain;
use renar_platform_database::Failure;
use serde_json::{Value, json};

use crate::bench::Bench;

/// A request to one of them.
pub struct Hook<'a> {
    /// The server.
    pub bench: &'a Bench,
    /// The query.
    pub query: HashMap<String, String>,
    /// The body.
    pub body: Bytes,
}

/// Why one can't do what it is asked.
pub struct HookError(StatusCode, String);

/// What one gives.
pub type Done = Result<Value, HookError>;

impl HookError {
    /// The request can't be used.
    pub fn unusable(reason: impl Into<String>) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, reason.into())
    }

    /// Something failed.
    pub fn failed(reason: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        let reason = reason.into().to_string();
        Self(StatusCode::INTERNAL_SERVER_ERROR, reason)
    }
}

impl From<sqlx::Error> for HookError {
    fn from(error: sqlx::Error) -> Self {
        Self::failed(error)
    }
}

impl From<Failure> for HookError {
    fn from(failure: Failure) -> Self {
        Self::failed(failure)
    }
}

impl Hook<'_> {
    /// A text of the query, or the usual one.
    pub fn text<'a>(&'a self, name: &str, usual: &'a str) -> &'a str {
        self.query.get(name).map_or(usual, String::as_str)
    }

    /// A number of the query.
    ///
    /// # Errors
    ///
    /// When it isn't one.
    pub fn number(&self, name: &str) -> Result<Option<i32>, HookError> {
        let read = |text: &String| text.parse().ok();
        match self.query.get(name).map(read) {
            Some(None) => Err(HookError::unusable(format!("{name} isn't a number"))),
            given => Ok(given.flatten()),
        }
    }

    /// The JSON body.
    ///
    /// # Errors
    ///
    /// When it isn't JSON.
    pub fn json(&self) -> Result<Value, HookError> {
        let read = serde_json::from_slice(&self.body);
        read.map_err(|error| HookError::unusable(error.to_string()))
    }
}

/// The answer to what was done.
pub fn ok() -> Value {
    json!({ "ok": true })
}

/// The answer when there is no such account, or nothing to do.
pub fn not_ok() -> Value {
    json!({ "ok": false })
}

/// The answer to a change of so many rows.
pub fn changed(rows: u64) -> Value {
    if rows > 0 { ok() } else { not_ok() }
}

/// Whether a path is one of theirs.
pub fn is_hook(path: &str) -> bool {
    path.starts_with("/_contract/") || path.starts_with("/_itest/")
}

/// The number at the end of a path.
fn item(text: &str) -> Result<i32, HookError> {
    let wrong = |_| HookError::unusable("not an item's number");
    text.parse().map_err(wrong)
}

async fn contract(hook: &Hook<'_>, asked: (&str, &str, Option<&str>)) -> Option<Done> {
    let bench = hook.bench;
    Some(match asked {
        ("POST", "reset", None) => bench
            .reset()
            .await
            .map(|()| ok())
            .map_err(HookError::failed),
        ("POST", "stop", None) => {
            bench.stop();
            Ok(ok())
        }
        ("GET", "mail_code", None) => {
            let code = bench.mailbox.last_code();
            Ok(json!({ "ok": code.is_some(), "code": code }))
        }
        ("POST", "site_settings", None) => site::change(hook).await,
        ("POST", "invite", None) => site::invite(hook).await,
        ("POST", "ban", Some(name)) => accounts::ban(hook, name).await,
        ("POST", "age_account", Some(name)) => accounts::age(hook, name).await,
        _ => return None,
    })
}

async fn itest(hook: &Hook<'_>, asked: (&str, &str, Option<&str>)) -> Option<Done> {
    Some(match asked {
        ("POST", "confirm_email", Some(name)) => accounts::confirm_email(hook, name).await,
        ("POST", "set_premium", Some(name)) => accounts::set_premium(hook, name).await,
        ("POST", "whitelist_reviewer", Some(name)) => accounts::let_review(hook, name).await,
        ("POST", "make_tester", Some(name)) => accounts::make_tester(hook, name).await,
        ("POST", "grant_role", Some(name)) => accounts::grant_role(hook, name).await,
        ("POST", "seed_authenticator", Some(name)) => authenticator::seed(hook, name).await,
        ("GET", "authenticator_code", Some(name)) => authenticator::code(hook, name).await,
        ("POST", "reset_authenticator_step", Some(name)) => {
            authenticator::reset_step(hook, name).await
        }
        ("POST", "seed_notification", Some(name)) => library::notify(hook, name).await,
        ("POST", "set_next_episode", Some(entry)) => match item(entry) {
            Ok(entry) => library::set_next_episode(hook, entry).await,
            Err(error) => Err(error),
        },
        ("POST", "set_episodes", Some(entry)) => match item(entry) {
            Ok(entry) => library::set_episodes(hook, entry).await,
            Err(error) => Err(error),
        },
        _ => return None,
    })
}

async fn done(bench: &Bench, request: Request) -> Option<Done> {
    let (head, body) = request.into_parts();
    let query = Query::try_from_uri(&head.uri).map(|Query(query)| query);
    let hook = Hook {
        bench,
        query: query.unwrap_or_default(),
        body: match body.collect().await {
            Ok(body) => body.to_bytes(),
            Err(error) => return Some(Err(HookError::unusable(error.to_string()))),
        },
    };
    let method = if head.method == Method::GET {
        "GET"
    } else {
        "POST"
    };
    let mut parts = head.uri.path().trim_start_matches('/').splitn(3, '/');
    let (family, name) = (parts.next()?, parts.next()?);
    let asked = (method, name, parts.next());
    match family {
        "_contract" => contract(&hook, asked).await,
        _ => itest(&hook, asked).await,
    }
}

/// Answers a request to one of them.
pub async fn answer(bench: &Bench, request: Request) -> Response {
    let (status, body) = match done(bench, request).await {
        Some(Ok(body)) => (StatusCode::OK, body),
        Some(Err(HookError(status, reason))) => {
            tracing::error!("a test-only route failed: {reason}");
            (status, json!({ "detail": reason }))
        }
        None => (StatusCode::NOT_FOUND, json!({ "detail": "Not Found" })),
    };
    plain(status, "application/json", body.to_string())
}
