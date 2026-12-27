/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.982942
+ Revised: 	2026/12/27 23:59:15.817565
*/

//! Which names are free.

use axum::http::StatusCode;
use chrono::{TimeDelta, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Rule, Text, json, not_kept};
use renar_model_auth::{NameProblem, username_key};
use renar_platform_database::Work;
use serde::Serialize;
use serde_json::Value;

const SHORTEST: usize = 3;
const LONGEST: usize = 50;

#[derive(Serialize)]
struct Availability {
    available: bool,
    reason: Option<&'static str>,
    message: Option<String>,
}

fn is_plain(name: &str) -> Result<(), String> {
    NameProblem::of(name).map_or(Ok(()), |problem| Err(problem.to_string()))
}

/// What the name of a new account may be.
#[must_use]
pub fn new_username() -> Text {
    Text::trimmed().checked(is_plain).long(SHORTEST, LONGEST)
}

/// Whether a name with this key can't be had now: an account has it, or one had it not long ago and
/// was deleted or got another name. One that asks for its own former name (`by`) may have it back.
///
/// # Errors
///
/// When the database fails.
pub async fn name_is_held(
    app: &App,
    work: &mut Work,
    (key, by): (&str, Option<i32>),
) -> Result<bool, ApiError> {
    let since = Utc::now() - TimeDelta::days(app.site().username_cooldown_days.into());
    Ok(work.name_is_taken(key).await? || work.name_is_cooling((key, by), since).await?)
}

/// `GET /auth/username-available`: asked as a name is typed on the sign-up screen, by the rules of
/// the sign-up itself.
pub async fn available(call: Call) -> Answer {
    let mut query = call.query();
    let typed = query.required("username", &Text::any());
    query.finish()?;
    let (reason, message) = match new_username().read(&Value::String(typed)) {
        Err(problems) => {
            let message = problems.first().map(|problem| problem.reason().to_owned());
            (Some("invalid"), message)
        }
        Ok(name) => {
            let mut work = call.app.database.begin().await?;
            let key = username_key(&name);
            let is_held = name_is_held(&call.app, &mut work, (&key, None)).await?;
            (is_held.then_some("taken"), None)
        }
    };
    // Never the typed name.
    tracing::debug!("a check of a name answered {}", reason.unwrap_or("free"));
    let availability = Availability {
        available: reason.is_none(),
        reason,
        message,
    };
    json(StatusCode::OK, &availability).map(not_kept)
}
