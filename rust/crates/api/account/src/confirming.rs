/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.188444
+ Revised: 	2026/12/25 21:08:13.931101
*/

//! Codes sent by e-mail, which prove that an address is the account owner's.
//!
//! Only a bcrypt hash of a code is stored: whoever reads the database must not be able to confirm
//! an account.

mod budget;
mod claim;
mod letters;
mod routes;

use chrono::{TimeDelta, Utc};
use rand::RngExt;
use renar_api_shared::{ApiError, App};
use renar_outside_mail::MailStatus;
use renar_platform_database::{NewCode, Work};

pub use budget::claim_send_slot;
pub use claim::{cancel_change, forget_codes};
pub use routes::{confirm, confirm_session, resend, resend_session, typed};

use crate::credentials::hashed;

/// What a code confirms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The address of a new account.
    Register,
    /// That the owner of the present address wants another.
    ChangeAuthorize,
    /// That the new address is the owner's too.
    ChangeConfirm,
}

impl Purpose {
    /// The two steps of changing a confirmed address.
    pub const CHANGE: [&'static str; 2] =
        [Self::ChangeAuthorize.name(), Self::ChangeConfirm.name()];

    /// Its name in the database.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::ChangeAuthorize => "change_authorize",
            Self::ChangeConfirm => "change_confirm",
        }
    }

    /// The purpose with this name.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Register, Self::ChangeAuthorize, Self::ChangeConfirm]
            .into_iter()
            .find(|purpose| purpose.name() == name)
    }
}

/// Stores a new code in place of the older ones for the same purpose, ends the transaction, and
/// mails the code once the request is answered: a slow mail service holds nobody up.
///
/// # Errors
///
/// When the database fails.
pub async fn mail_code(
    app: &App,
    mut work: Work,
    (user_id, to): (i32, String),
    purpose: Purpose,
) -> Result<(), ApiError> {
    let code = format!("{:06}", rand::rng().random_range(0..1_000_000));
    let good_for = TimeDelta::minutes(app.site().confirmation_code_ttl_minutes.into());
    work.void_codes(user_id, &[purpose.name()]).await?;
    let new = NewCode {
        user_id,
        code_hash: &hashed(app, code.clone()).await?,
        purpose: purpose.name(),
        expires_at: Utc::now() + good_for,
    };
    work.add_code(&new).await?;
    work.commit().await?;
    let letter = letters::letter(&app.site(), (to, &code), purpose);
    let sender = app.clone();
    app.later(async move {
        if sender.mailer.send(letter).await == MailStatus::NotConfigured {
            let purpose = purpose.name();
            tracing::warn!(
                "the {purpose} code of account {user_id} isn't sent: e-mail sending is not \
                 configured (BREVO_API_KEY is empty)"
            );
        }
    });
    Ok(())
}
