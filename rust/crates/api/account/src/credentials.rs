/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.131353
+ Revised: 	2026/12/27 21:29:36.711213
*/

//! Who a name or an address belongs to, and whether the password fits.

use std::time::Duration;

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, App, Text, aside};
use renar_model_auth::{
    BCRYPT_MAX_BYTES, email_key, normalize_email, password_fits, typed_email, username_key,
};
use renar_model_guard::{Subject, is_nobodys};
use renar_platform_database::{Account, Failure, Work};

pub const TOO_MANY: &str = "Too many failed sign-in attempts. Please try again later.";
pub const BANNED: &str = "This account has been banned";
/// What wrong credentials are answered with.
pub const WRONG: ApiError =
    ApiError::Refused(StatusCode::UNAUTHORIZED, "Incorrect username or password");
/// The fewest characters of a new password.
const SHORTEST: usize = 8;
/// The most characters of a new password.
const LONGEST: usize = 128;
/// How long a wrong answer waits once a name had too many of them, from wherever.
const PENALTY: Duration = Duration::from_secs(1);

/// What someone typed to sign in, and where.
pub struct Typed {
    /// A username or an address.
    pub name: String,
    /// The password.
    pub password: String,
    /// The caller's address.
    pub ip: String,
}

fn fits_the_hash(password: &str) -> Result<(), String> {
    if password.len() > BCRYPT_MAX_BYTES {
        return Err(format!("Password must be at most {BCRYPT_MAX_BYTES} bytes"));
    }
    Ok(())
}

/// What a new password may be.
#[must_use]
pub fn new_password() -> Text {
    Text::any().long(SHORTEST, LONGEST).then(fits_the_hash)
}

/// The address wins: an old account may have someone else's address as its name, and must not
/// catch that person's sign-ins. It is read as the sign-up reads it; an old account may have one
/// that the sign-up would refuse by now, so any other text is looked for as it is too.
async fn find(work: &mut Work, name: &str) -> Result<Option<Account>, Failure> {
    // No stored value holds a NUL, and the database refuses to compare with one.
    if name.contains('\0') || is_nobodys(name) {
        return Ok(None);
    }
    let email = typed_email(name).unwrap_or_else(|| normalize_email(name));
    match work.account_by_email(&email_key(&email)).await? {
        Some(account) => Ok(Some(account)),
        None => work.account_by_key(&username_key(name)).await,
    }
}

/// Checks a password away from the threads that answer requests. Without an account a hash is
/// checked all the same, so the time it takes doesn't tell which accounts exist.
///
/// # Errors
///
/// When the check ends early, which is a bug.
pub async fn password_opens(
    app: &App,
    hash: Option<String>,
    password: String,
) -> Result<bool, ApiError> {
    let app = app.clone();
    let check = move || {
        hash.map_or_else(
            || {
                app.hasher.check_decoy(&password);
                false
            },
            |hash| password_fits(&password, &hash),
        )
    };
    aside(check).await
}

/// The hash of a new password, made away from the threads that answer requests.
///
/// # Errors
///
/// When it is longer than any that was let through, which is a bug.
pub async fn hashed(app: &App, password: String) -> Result<String, ApiError> {
    let app = app.clone();
    let hash = aside(move || app.hasher.hash(&password)).await?;
    hash.map_err(|error| ApiError::Crash(error.to_string()))
}

/// Makes a wrong answer wait once its subject had too many. The wait depends only on what was
/// typed, so it says nothing about which accounts exist.
pub async fn slow_down(app: &App, subject: &Subject) {
    let is_over = app
        .budgets
        .is_over_ceiling(subject, &app.site().limits, Utc::now());
    if !app.settings.abuse_guard_enabled || !is_over {
        return;
    }
    let Ok(_room) = app.penalties.try_acquire() else {
        tracing::warn!("too many wrong sign-ins wait already: one is answered at once");
        return;
    };
    tracing::warn!("an account's sign-in budget is spent: a wrong answer waits");
    tokio::time::sleep(PENALTY).await;
}

/// The account these credentials open.
///
/// Two budgets count here. One address gets so many tries at a name and then none, right or
/// wrong. All addresses together only make wrong answers slower, so nobody can lock an owner out.
/// The account is counted by its number too, so its name and its address share one budget.
///
/// # Errors
///
/// When the budget is spent, they fit no account, or it is banned.
pub async fn authenticate(app: &App, typed: Typed) -> Result<Account, ApiError> {
    let Typed { name, password, ip } = typed;
    let typed = Subject::typed(&name);
    reserve(app, &typed, &ip).map_err(|wait| ApiError::Throttled(TOO_MANY, wait))?;
    let mut work = app.database.begin().await?;
    let mut account = find(&mut work, &name).await?;
    // The check takes long: the connection goes back first.
    work.commit().await?;
    let login = account.as_ref().map(|account| Subject::Login(account.id));
    if let Some(login) = login
        .as_ref()
        .filter(|login| reserve(app, login, &ip).is_err())
    {
        tracing::warn!("a sign-in from {ip} is refused, too many failed: {login:?}");
        account = None;
    }
    let hash = account
        .as_ref()
        .map(|account| account.password_hash.clone());
    let is_right = password_opens(app, hash, password).await?;
    let Some(account) = account.filter(|_| is_right) else {
        slow_down(app, &login.unwrap_or(typed)).await;
        return Err(WRONG);
    };
    app.budgets.clear(&typed, &ip);
    app.budgets.clear(&Subject::Login(account.id), &ip);
    if account.banned {
        return Err(ApiError::Refused(StatusCode::FORBIDDEN, BANNED));
    }
    Ok(account)
}

/// An account as a request found it when it checked its password, or a session made with it.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    /// Its id.
    pub id: i32,
    /// The hash of the password it had.
    pub password_hash: &'a str,
}

impl<'a> From<&'a Account> for Seen<'a> {
    fn from(account: &'a Account) -> Self {
        Self {
            id: account.id,
            password_hash: &account.password_hash,
        }
    }
}

/// The account as it is now, held until the transaction ends. What a request read of it before it
/// checked a password, a code or a picture may be out of date by the time it writes. None when it
/// is gone, or has another password: whoever asks proved the old one.
///
/// # Errors
///
/// When the database fails.
pub async fn unchanged(work: &mut Work, seen: Seen<'_>) -> Result<Option<Account>, ApiError> {
    let now = work.lock_account(seen.id).await?;
    Ok(now.filter(|now| now.password_hash == seen.password_hash))
}

/// The same, where such a change is answered like a wrong password.
///
/// # Errors
///
/// When it is gone or has another password, or the database fails.
pub async fn hold(work: &mut Work, seen: &Account) -> Result<Account, ApiError> {
    unchanged(work, seen.into()).await?.ok_or(WRONG)
}

/// What a wrong one is answered with when someone who is signed in is asked for the password again.
pub const NOT_THE_PRESENT: &str = "Current password is incorrect";

/// Asks someone who is signed in for the password again: a stolen token must not give endless
/// guesses at it. Its budget isn't the sign-in's, which anybody can use up to keep the owner from
/// changing the password. `refused` is what a wrong one is answered with.
///
/// # Errors
///
/// When it is wrong, or the budget is spent.
pub async fn prove_password(
    app: &App,
    account: &Account,
    (password, ip): (String, &str),
    refused: StatusCode,
) -> Result<(), ApiError> {
    let subject = Subject::PasswordAgain(account.id);
    reserve(app, &subject, ip).map_err(|wait| ApiError::Throttled(TOO_MANY, wait))?;
    let hash = Some(account.password_hash.clone());
    if !password_opens(app, hash, password).await? {
        return Err(ApiError::Refused(refused, NOT_THE_PRESENT));
    }
    app.budgets.clear(&subject, ip);
    Ok(())
}

/// Counts a try, or gives the seconds to wait. With the guard off nothing is counted.
fn reserve(app: &App, subject: &Subject, ip: &str) -> Result<(), i64> {
    if !app.settings.abuse_guard_enabled {
        return Ok(());
    }
    let counted = app
        .budgets
        .reserve((subject.clone(), ip), &app.site().limits, Utc::now());
    counted.map(drop)
}
