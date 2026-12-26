/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:56.689843
+ Revised: 	2026/12/26 01:26:05.364120
*/

//! How a paired phone signs in, in JSON: it is paired with a code, asks for a challenge, and gets
//! a session for its signature.
//!
//! Whatever is wrong gets one same answer and is an offence of the address. The challenge is the
//! exception: every number gets one, so nobody learns which phones there are, but only a real
//! phone's is ever held.

use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_shared::{Answer, ApiError, App, Asked, Call, Route, Text, Whole, json};
use renar_model_auth::{PanelStage, same_secret, strip};
use renar_platform_database::panel::Phone;
use serde_json::json;

use crate::one_use::{OneUse, Terms, random_token};
use crate::phone_keys::{bytes, has_signed, is_key};
use crate::phones::{MOST, Pairings};
use crate::session::{Opening, fingerprint, opened};

/// The longest name of a phone that is kept.
const LONGEST_NAME: usize = 60;
const NO_NAME: &str = "Phone";
const ID: Whole = Whole::between(1, i32::MAX as i64);
const CHALLENGE: Terms = Terms {
    lasts: Duration::from_mins(1),
    // Asking again doesn't cancel the one a phone is using.
    each: 5,
};

/// The challenges that wait for a signature, each with its phone.
#[derive(Default)]
struct Challenges(OneUse);

/// Why a phone is refused: for the log, never for the answer.
enum Refused {
    Because(String),
    Error(ApiError),
}

impl<E: Into<ApiError>> From<E> for Refused {
    fn from(error: E) -> Self {
        Self::Error(error.into())
    }
}

fn because(reason: impl Into<String>) -> Refused {
    Refused::Because(reason.into())
}

pub fn routes() -> [Route; 3] {
    [
        Route::new(Method::POST, "/admin/devices/pair", pair),
        Route::new(Method::POST, "/admin/devices/challenge", challenge),
        Route::new(Method::POST, "/admin/devices/session", session),
    ]
}

async fn note_refusal((app, asked): (&App, &Asked), reason: &str) {
    let ip = app.client_ip(asked);
    let step = asked.path.rsplit('/').next().unwrap_or_default();
    tracing::warn!("a phone's {step} is refused from {ip}: {reason}");
    app.note_panel_offence(&ip).await;
}

async fn refused_as(call: &Call, refused: Refused) -> Answer {
    match refused {
        Refused::Error(error) => Err(error),
        Refused::Because(reason) => {
            note_refusal((&call.app, &call.asked), &reason).await;
            json(StatusCode::UNAUTHORIZED, &json!({ "detail": "Refused" }))
        }
    }
}

async fn pair(mut call: Call) -> Answer {
    let mut sent = call.json().await?.fields();
    let code = sent.required("code", &Text::any().at_most(64));
    let name = sent.or("name", &Text::any().at_most(200), String::new());
    let key = sent.required("public_key", &Text::any().at_most(512));
    sent.finish()?;
    match paired(&call.app, &code, (&name, &key)).await {
        Ok(id) => json(StatusCode::OK, &json!({ "device_id": id })),
        Err(refused) => refused_as(&call, refused).await,
    }
}

async fn paired(app: &App, code: &str, (name, key): (&str, &str)) -> Result<i32, Refused> {
    let owner = app.memory::<Pairings>().0.take(code, Instant::now());
    let (user_id, made_under) = owner.ok_or_else(|| because("unknown, used or expired code"))?;
    let key = bytes(key)
        .filter(|key| is_key(key))
        .ok_or_else(|| because("no P-256 key"))?;
    let name: String = strip(name).chars().take(LONGEST_NAME).collect();
    let name = if name.is_empty() { NO_NAME } else { &name };
    let mut work = app.database.begin().await?;
    // The role may be gone, or the account closed, since the code was made.
    let holder = work.lock_for_pairing(user_id).await?;
    let holder =
        holder.ok_or_else(|| because(format!("account {user_id} can't pair phones any more")))?;
    if !same_secret(&made_under, &fingerprint(app, &holder)) {
        let what = "password, role or authenticator changed since the code was made";
        return Err(because(format!("account {user_id}: its {what}")));
    }
    if work.phones_of(user_id).await?.len() >= MOST {
        return Err(because(format!("account {user_id} has {MOST} phones")));
    }
    let id = work.add_phone(user_id, (name, &key)).await?;
    work.commit().await?;
    tracing::warn!("admin account {user_id} paired phone {id}: {name:?}");
    Ok(id)
}

/// The phone, if there is one whose account can sign in.
async fn usable(app: &App, id: i32) -> Result<Phone, Refused> {
    let mut work = app.database.begin().await?;
    let phone = work.usable_phone(id).await?;
    phone.ok_or_else(|| because(format!("there is no usable phone {id}")))
}

fn phone_id(sent: &mut renar_api_shared::Fields) -> i32 {
    let id = sent.required("device_id", &ID);
    i32::try_from(id).unwrap_or_default()
}

async fn challenge(mut call: Call) -> Answer {
    let mut sent = call.json().await?.fields();
    let id = phone_id(&mut sent);
    sent.finish()?;
    // Made for a phone that isn't there too, and then held for nobody.
    let challenge = random_token::<32>();
    let held = match usable(&call.app, id).await {
        Ok(_) => {
            let challenges = call.app.memory::<Challenges>();
            let is_held = challenges
                .0
                .hold((&challenge, id), CHALLENGE, Instant::now());
            is_held
                .then_some(())
                .ok_or_else(|| "too many challenges are waiting".to_owned())
        }
        Err(Refused::Because(reason)) => Err(reason),
        Err(Refused::Error(error)) => return Err(error),
    };
    if let Err(reason) = held {
        note_refusal((&call.app, &call.asked), &reason).await;
    }
    json(StatusCode::OK, &json!({ "challenge": challenge }))
}

async fn session(mut call: Call) -> Answer {
    let mut sent = call.json().await?.fields();
    let id = phone_id(&mut sent);
    let challenge = sent.required("challenge", &Text::any().at_most(64));
    let signature = sent.required("signature", &Text::any().at_most(256));
    sent.finish()?;
    match signed_in(&call, id, (&challenge, &signature)).await {
        Ok(response) => Ok(response),
        Err(refused) => refused_as(&call, refused).await,
    }
}

async fn signed_in(
    call: &Call,
    id: i32,
    (challenge, signature): (&str, &str),
) -> Result<Response, Refused> {
    let (app, asked) = (&call.app, &call.asked);
    let owner = app.memory::<Challenges>().0.take(challenge, Instant::now());
    let owner = owner.ok_or_else(|| because("unknown, used or expired challenge"))?;
    if owner != id {
        let reason = format!("the challenge was for phone {owner}, not {id}");
        return Err(because(reason));
    }
    let phone = usable(app, id).await?;
    let host = asked.header("host").unwrap_or_default();
    let signature = bytes(signature).ok_or_else(|| because("malformed signature"))?;
    if !has_signed(&phone.public_key, (&host, id), challenge, &signature) {
        return Err(because(format!("phone {id}: wrong signature")));
    }
    let mut work = app.database.begin().await?;
    work.note_phone_use(id).await?;
    let holder = work.holder(phone.user_id).await?;
    let holder = holder.ok_or_else(|| because(format!("phone {id}: its role is gone")))?;
    work.commit().await?;
    let (user_id, name) = (phone.user_id, &phone.name);
    tracing::warn!("admin account {user_id} signed in with phone {id}: {name:?}");
    let opening = Opening {
        stage: PanelStage::Full,
        phone_id: Some(id),
    };
    let response = json(StatusCode::OK, &json!({ "ok": true }))?;
    Ok(opened(app, (asked, response), (&holder, opening)))
}
