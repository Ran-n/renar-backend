/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.131353
+ Revised: 	2026/12/25 14:35:49.131353
*/

//! Who a name or an address belongs to, and whether the password fits.

use std::time::Duration;

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, App};
use renar_model_auth::{check_decoy, normalize_email, password_fits, username_key};
use renar_model_guard::Subject;
use renar_platform_database::{Account, Failure, Work};

pub const TOO_MANY: &str = "Too many failed sign-in attempts. Please try again later.";
pub const BANNED: &str = "This account has been banned";
const WRONG: &str = "Incorrect username or password";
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

/// The address wins: an old account may have someone else's address as its name, and must not
/// catch that person's sign-ins.
async fn find(work: &mut Work, name: &str) -> Result<Option<Account>, Failure> {
    // No stored value holds a NUL, and the database refuses to compare with one.
    if name.contains('\0') {
        return Ok(None);
    }
    match work.account_by_email(&normalize_email(name)).await? {
        Some(account) => Ok(Some(account)),
        None => work.account_by_key(&username_key(name)).await,
    }
}

/// Checks a password away from the threads that answer requests. Without an account a hash is
/// checked all the same, so the time it takes doesn't tell which accounts exist.
async fn fits(account: Option<&Account>, password: String) -> Result<bool, ApiError> {
    let hash = account.map(|account| account.password_hash.clone());
    let check = move || {
        hash.map_or_else(
            || {
                check_decoy(&password);
                false
            },
            |hash| password_fits(&password, &hash),
        )
    };
    let checked = tokio::task::spawn_blocking(check).await;
    checked.map_err(|error| ApiError::Crash(format!("the password check ended early: {error}")))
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
    let is_right = fits(account.as_ref(), password).await?;
    let Some(account) = account.filter(|_| is_right) else {
        slow_down(app, &login.unwrap_or(typed)).await;
        return Err(ApiError::Refused(StatusCode::UNAUTHORIZED, WRONG));
    };
    app.budgets.clear(&typed, &ip);
    app.budgets.clear(&Subject::Login(account.id), &ip);
    if account.banned {
        return Err(ApiError::Refused(StatusCode::FORBIDDEN, BANNED));
    }
    Ok(account)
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
