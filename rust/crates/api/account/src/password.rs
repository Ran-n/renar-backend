/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.661386
+ Revised: 	2026/12/25 21:08:14.070333
*/

//! `POST /auth/change_password`.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Text, json};

use crate::codes::{Attempt, Kinds, LONGEST_CODE, check_code};
use crate::credentials::{NOT_THE_PRESENT, hashed, new_password, prove_password, unchanged};
use crate::login::Token;

/// Changes the password of whoever is signed in, who proves the present one and, with an
/// authenticator, a code. Every older session ends, this one too, so it gets a new token.
pub async fn change(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let app = &call.app;
    let (_, account) = app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let present = fields.required("current_password", &Text::any());
    let new = fields.required("new_password", &new_password());
    let code = fields.optional("code", &Text::any().at_most(LONGEST_CODE));
    fields.finish()?;
    let ip = app.client_ip(&call.asked);
    prove_password(app, &account, (present, &ip), StatusCode::UNAUTHORIZED).await?;
    if account.authenticator_enabled {
        let attempt = Attempt {
            code: &code.unwrap_or_default(),
            ip: &ip,
            refused: StatusCode::BAD_REQUEST,
            kinds: Kinds::AppOnly,
        };
        check_code(app, account.id, attempt).await?;
    }
    let hash = hashed(app, new).await?;
    let mut work = app.database.begin().await?;
    if unchanged(&mut work, (&account).into()).await?.is_none() {
        return Err(ApiError::Refused(StatusCode::UNAUTHORIZED, NOT_THE_PRESENT));
    }
    let changed_at = work.change_password(account.id, &hash).await?;
    work.commit().await?;
    json(StatusCode::OK, &Token::new(app, account.id, changed_at))
}
