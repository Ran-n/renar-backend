/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.188444
+ Revised: 	2026/12/29 09:20:36.747425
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
use renar_model_auth::email_hash;
use renar_outside_mail::{Letter, MailStatus};
use renar_platform_database::{Account, NewCode, Work};

pub use budget::{check_day, claim_send_slot};
pub use claim::{cancel_change, forget_codes};
pub use routes::{confirm, confirm_session, resend, resend_session, typed};

use crate::credentials::hashed;

/// What a code confirms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The address of a new account.
    Register,
    /// The address that an account moves to. Whoever asked for the move proved to be the owner.
    Change,
}

impl Purpose {
    /// Its name in the database.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Change => "change_confirm",
        }
    }

    /// The purpose with this name.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Register, Self::Change]
            .into_iter()
            .find(|purpose| purpose.name() == name)
    }
}

/// A code to be mailed, with the hash that is stored of it. Making that takes long, so it is made
/// before a transaction begins: no connection waits for it, and no row that others need.
pub struct Code {
    digits: String,
    hash: String,
}

impl Code {
    /// Makes one.
    ///
    /// # Errors
    ///
    /// When it can't be hashed, which is a bug.
    pub async fn new(app: &App) -> Result<Self, ApiError> {
        let digits = format!("{:06}", rand::rng().random_range(0..1_000_000));
        let hash = hashed(app, digits.clone()).await?;
        Ok(Self { digits, hash })
    }

    /// Makes one for an account, unless it had as many as it may: [`claim_send_slot`] refuses it then.
    ///
    /// # Errors
    ///
    /// When it can't be hashed, which is a bug.
    pub async fn for_account(app: &App, user_id: i32) -> Result<Option<Self>, ApiError> {
        if budget::is_spent(app, user_id) {
            return Ok(None);
        }
        Self::new(app).await.map(Some)
    }

    /// This one, or a new one after all: what the account looked like before it was held has changed.
    ///
    /// # Errors
    ///
    /// When it can't be hashed, which is a bug.
    pub async fn or_new(made: Option<Self>, app: &App) -> Result<Self, ApiError> {
        match made {
            Some(code) => Ok(code),
            None => Self::new(app).await,
        }
    }
}

/// Where a code goes, and for whom.
pub struct Recipient {
    user_id: i32,
    address: String,
    /// Whether the account has shown before that the address is its owner's.
    is_proven: bool,
}

impl Recipient {
    /// The address that an account has.
    pub fn present(account: &Account) -> Self {
        Self {
            user_id: account.id,
            address: account.email.clone(),
            is_proven: account.email_confirmed && !account.email_confirmation_bypassed,
        }
    }

    /// One that an account names and that may be anybody's.
    pub const fn unproven(user_id: i32, address: String) -> Self {
        Self {
            user_id,
            address,
            is_proven: false,
        }
    }
}

/// Stores a new code in place of the older ones for the same purpose, ends the transaction, and
/// mails the code once the request is answered: a slow mail service holds nobody up.
///
/// # Errors
///
/// When the account or the address had as many codes as it may in a day, or the database fails.
/// Nothing of the transaction is kept then.
pub async fn mail_code(
    app: &App,
    mut work: Work,
    to: Recipient,
    (purpose, code): (Purpose, Code),
) -> Result<(), ApiError> {
    let good_for = TimeDelta::minutes(app.site().confirmation_code_ttl_minutes.into());
    check_day(app, &mut work, (&to, purpose)).await?;
    let (user_id, address_hash) = (to.user_id, email_hash(&to.address));
    work.void_codes(user_id, &[purpose.name()]).await?;
    let new = NewCode {
        user_id,
        code_hash: &code.hash,
        purpose: purpose.name(),
        expires_at: Utc::now() + good_for,
        address_hash: &address_hash,
    };
    work.add_code(&new).await?;
    budget::note_many(app, &mut work).await?;
    work.commit().await?;
    let letter = letters::code(&app.site(), (to.address, &code.digits), purpose);
    post(app, letter, format!("{} code", purpose.name()), user_id);
    Ok(())
}

/// Sends a letter to an account once the request is answered. `what` names it in the log.
fn post(app: &App, letter: Letter, what: String, user_id: i32) {
    let sender = app.clone();
    app.later(async move {
        if sender.mailer.send(letter).await == MailStatus::NotConfigured {
            tracing::warn!(
                "the {what} of account {user_id} isn't sent: e-mail sending is not configured \
                 (BREVO_API_KEY is empty)"
            );
        }
    });
}

/// Tells the address an account had that it has another now, if that one was its owner's.
fn tell_former(app: &App, former: Recipient, username: &str) {
    if !former.is_proven {
        return;
    }
    let letter = letters::moved(&app.site(), former.address, username);
    post(
        app,
        letter,
        "notice of a new address".to_owned(),
        former.user_id,
    );
}
