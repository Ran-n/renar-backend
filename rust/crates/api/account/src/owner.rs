/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 09:20:36.419475
+ Revised: 	2026/12/29 09:20:36.419475
*/

//! The proof that whoever is signed in is the account's owner, asked again before its address changes: a
//! session alone may be a lost phone's or a stolen token's.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App, Fields, Text};
use renar_platform_database::Account;

use crate::codes::{Attempt, Kinds, LONGEST_CODE, check_code};
use crate::credentials::prove_password;

/// What a change of address without the password is answered with. Apps older than this rule don't ask for it.
pub const PASSWORD_NEEDED: ApiError = ApiError::Refused(
    StatusCode::BAD_REQUEST,
    "Changing the email needs your password: update the app",
);
/// What it is answered with when the account's authenticator must agree too.
const CODE_NEEDED: ApiError = ApiError::Refused(StatusCode::BAD_REQUEST, "code_required");

/// What was sent as proof.
#[derive(Default)]
pub struct Proof {
    password: Option<String>,
    code: Option<String>,
}

impl Proof {
    /// Reads `current_password` and `code`. Neither has to be there: most changes need no proof.
    pub fn read(fields: &mut Fields) -> Self {
        Self {
            password: fields.optional("current_password", &Text::any()),
            code: fields.optional("code", &Text::any().at_most(LONGEST_CODE)),
        }
    }

    /// Checks the password and, with an authenticator, a code of it. Leaving one out costs no guess.
    /// Nothing is answered with 401, which the app takes for the session's end.
    ///
    /// # Errors
    ///
    /// When one is missing or wrong, or too many were.
    pub async fn check(
        self,
        app: &App,
        (account, ip): (&Account, &str),
    ) -> Result<Proven, ApiError> {
        let given = |text: Option<String>| text.filter(|text| !text.is_empty());
        let password = given(self.password).ok_or(PASSWORD_NEEDED)?;
        let code = given(self.code);
        if account.authenticator_enabled && code.is_none() {
            return Err(CODE_NEEDED);
        }
        prove_password(app, account, (password, ip), StatusCode::BAD_REQUEST).await?;
        if let Some(code) = code.filter(|_| account.authenticator_enabled) {
            let attempt = Attempt {
                code: &code,
                ip,
                refused: StatusCode::BAD_REQUEST,
                kinds: Kinds::AppOnly,
            };
            check_code(app, account.id, attempt).await?;
        }
        Ok(Proven::now(account))
    }
}

/// An owner who proved it. The password itself is looked at again when the account is held.
#[derive(Debug, Clone, Copy)]
pub struct Proven {
    authenticator_version: i32,
}

impl Proven {
    /// The owner of `account`, who proved it just now.
    pub const fn now(account: &Account) -> Self {
        Self {
            authenticator_version: account.authenticator_version,
        }
    }

    /// Refuses an account whose authenticator was turned on or off since: another proof is due.
    ///
    /// # Errors
    ///
    /// The refusal.
    pub fn still_holds(self, account: &Account) -> Result<(), ApiError> {
        if self.authenticator_version == account.authenticator_version {
            Ok(())
        } else {
            Err(CODE_NEEDED)
        }
    }
}
