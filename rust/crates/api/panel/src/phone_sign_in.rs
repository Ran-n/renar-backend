/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:56.689843
+ Revised: 	2026/12/27 23:59:17.684798
*/

//! How a paired phone signs in, in JSON: it is paired with a code, asks for a challenge, and gets
//! a session for its signature.
//!
//! Whatever is wrong gets one same answer and is an offence of the address, but for a challenge
//! that is no longer good and was signed by the phone's own key: nobody else can do that. Every
//! number gets a challenge, so nobody learns which phones there are.

use std::time::Instant;

use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_shared::{Answer, ApiError, App, Asked, Call, Route, Text, Whole, json};
use renar_model_auth::{PanelStage, same_secret, strip};
use renar_platform_database::panel::Phone;
use serde_json::json;

use crate::challenges::Challenges;
use crate::phone_keys::{bytes, has_signed, is_key};
use crate::phones::{MOST, Pairings};
use crate::session::{Opening, fingerprint, opened};

/// The longest name of a phone that is kept.
const LONGEST_NAME: usize = 60;
const NO_NAME: &str = "Phone";
const ID: Whole = Whole::between(1, i32::MAX as i64);

/// Why a phone is refused: for the log, never for the answer.
enum Refused {
    Because(String),
    /// Its own key signed a challenge that is no longer good, which is no offence.
    Late(i32),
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
        Refused::Error(error) => return Err(error),
        Refused::Because(reason) => note_refusal((&call.app, &call.asked), &reason).await,
        Refused::Late(id) => {
            tracing::info!("phone {id} signed a used, expired or unknown challenge");
        }
    }
    json(StatusCode::UNAUTHORIZED, &json!({ "detail": "Refused" }))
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
    tracing::warn!("admin account {user_id} paired phone {id}");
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
    match usable(&call.app, id).await {
        Ok(_) | Err(Refused::Late(_)) => {}
        Err(Refused::Because(reason)) => note_refusal((&call.app, &call.asked), &reason).await,
        Err(Refused::Error(error)) => return Err(error),
    }
    let challenge = call.app.memory::<Challenges>().make(id, Instant::now());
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
    let phone = usable(app, id).await?;
    let host = asked.header("host").unwrap_or_default();
    let signature = bytes(signature).ok_or_else(|| because("malformed signature"))?;
    if !has_signed(&phone.public_key, (&host, id), challenge, &signature) {
        return Err(because(format!("phone {id}: wrong signature")));
    }
    let challenges = app.memory::<Challenges>();
    if !challenges.take((challenge, id), Instant::now()) {
        return Err(Refused::Late(id));
    }
    let mut work = app.database.begin().await?;
    work.note_phone_use(id).await?;
    let holder = work.holder(phone.user_id).await?;
    let holder = holder.ok_or_else(|| because(format!("phone {id}: its role is gone")))?;
    work.commit().await?;
    let user_id = phone.user_id;
    tracing::warn!("admin account {user_id} signed in with phone {id}");
    let opening = Opening {
        stage: PanelStage::Full,
        phone_id: Some(id),
    };
    let response = json(StatusCode::OK, &json!({ "ok": true }))?;
    Ok(opened(app, (asked, response), (&holder, opening)))
}
