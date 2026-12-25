/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.033984
+ Revised: 	2026/12/25 17:57:55.033984
*/

//! Confirming an action with an authenticator code while signed in already.
//!
//! The session proves the password and a code, so a wrong one here is the admin's slip and no
//! offence. Guesses still count against the account's budget, the sign-in's, so a stolen session
//! can't try them all.

use axum::http::StatusCode;
use renar_api_account::{Checked, Kinds, reserve_guess, try_code};
use renar_api_shared::ApiError;
use renar_model_guard::Subject;

use crate::code_step::{JUST_USED, TOO_MANY, WRONG};
use crate::route::Visit;
use crate::session::Admin;

/// Why a code confirms nothing, and with which status it is said.
pub type Refusal = (StatusCode, &'static str);

/// Uses the code up; `None` when it is right.
pub async fn refusal(
    visit: &Visit,
    admin: &Admin,
    code: &str,
) -> Result<Option<Refusal>, ApiError> {
    let (name, ip) = (&admin.username, visit.ip());
    let subject = Subject::AuthenticatorCode(admin.user_id);
    let Ok(guess) = reserve_guess(&visit.app, &subject, &ip) else {
        tracing::warn!("a confirming code of admin {name} waits for {ip}");
        return Ok(Some((StatusCode::TOO_MANY_REQUESTS, TOO_MANY)));
    };
    let checked = try_code(&visit.app, admin.user_id, (code, Kinds::AppOnly)).await?;
    let reason = match checked {
        Checked::Accepted { .. } => {
            visit.app.budgets.clear(&subject, &ip);
            return Ok(None);
        }
        // Mostly the one just typed at the sign-in: it is right, so it costs nothing.
        Checked::Reused => {
            if let Some(guess) = guess {
                visit.app.budgets.refund(&guess);
            }
            JUST_USED
        }
        Checked::Wrong => WRONG,
    };
    tracing::warn!("a confirming code of admin {name} from {ip} is refused: {checked:?}");
    Ok(Some((StatusCode::UNAUTHORIZED, reason)))
}
