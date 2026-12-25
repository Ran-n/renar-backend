/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.047379
+ Revised: 	2026/12/25 15:41:06.747430
*/

//! What happens to an account without its owner: a confirmed address, premium, a role, a ban.

use chrono::{TimeDelta, Utc};
use renar_model_auth::username_key;
use sqlx::{Encode, Postgres, Type};

use super::{Done, Hook, HookError, changed, not_ok, ok};

/// The number of the account with this name.
///
/// # Errors
///
/// When the database fails.
pub async fn number_of(hook: &Hook<'_>, name: &str) -> Result<Option<i32>, HookError> {
    let find = sqlx::query_scalar("SELECT id FROM users WHERE username_key = $1");
    let find = find.bind(username_key(name));
    Ok(find.fetch_optional(&hook.bench.pool).await?)
}

/// Runs a change of one account, whose name's key is `$1` and whose value is `$2`.
async fn change<'q, T>(hook: &Hook<'_>, (sql, name): (&'static str, &str), value: T) -> Done
where
    T: Encode<'q, Postgres> + Type<Postgres> + Send + 'q,
{
    let change = sqlx::query(sql).bind(username_key(name)).bind(value);
    let done = change.execute(&hook.bench.pool).await?;
    Ok(changed(done.rows_affected()))
}

pub async fn confirm_email(hook: &Hook<'_>, name: &str) -> Done {
    let sql = "UPDATE users SET email_confirmed = $2 WHERE username_key = $1";
    change(hook, (sql, name), true).await
}

pub async fn set_premium(hook: &Hook<'_>, name: &str) -> Done {
    let days = hook.number("days")?.unwrap_or(30);
    let until = Utc::now() + TimeDelta::days(days.into());
    let sql = "UPDATE users SET premium_until = $2 WHERE username_key = $1";
    change(hook, (sql, name), until).await
}

pub async fn ban(hook: &Hook<'_>, name: &str) -> Done {
    let sql = "UPDATE users SET banned = true, ban_reason = $2 WHERE username_key = $1";
    change(hook, (sql, name), "banned by admin=contract").await
}

pub async fn age(hook: &Hook<'_>, name: &str) -> Done {
    let days = hook.number("days")?;
    let days = days.ok_or_else(|| HookError::unusable("days is needed"))?;
    let sql = "UPDATE users SET created_at = created_at - make_interval(days => $2)
        WHERE username_key = $1";
    change(hook, (sql, name), days).await
}

pub async fn let_review(hook: &Hook<'_>, name: &str) -> Done {
    let sql = "INSERT INTO review_whitelist (user_id, created_at)
        SELECT id, $2 FROM users WHERE username_key = $1
        AND NOT EXISTS (SELECT FROM review_whitelist WHERE user_id = users.id)";
    change(hook, (sql, name), Utc::now()).await?;
    let account = number_of(hook, name).await?;
    Ok(account.map_or_else(not_ok, |_| ok()))
}

/// As the server's `tester-invite` command: the perks come at once to an account that proved its
/// address.
pub async fn make_tester(hook: &Hook<'_>, name: &str) -> Done {
    let sql = "INSERT INTO tester_invites (email, created_at)
        SELECT email, $2 FROM users WHERE username_key = $1 ON CONFLICT DO NOTHING";
    change(hook, (sql, name), Utc::now()).await?;
    let app = hook.bench.app().await;
    let mut work = app.database.begin().await?;
    let account = work.account_by_key(&username_key(name)).await?;
    let proven =
        account.filter(|account| account.email_confirmed && !account.email_confirmation_bypassed);
    let Some(account) = proven else {
        return Ok(not_ok());
    };
    work.claim_tester_perks(account.id).await?;
    work.commit().await?;
    Ok(account.tester_since.map_or_else(ok, |_| not_ok()))
}

pub async fn grant_role(hook: &Hook<'_>, name: &str) -> Done {
    let role = hook.text("role", "admin");
    if !["admin", "moderator"].contains(&role) {
        return Err(HookError::unusable("no such role"));
    }
    let Some(id) = number_of(hook, name).await? else {
        return Ok(not_ok());
    };
    let app = hook.bench.app().await;
    let mut work = app.database.begin().await?;
    work.set_role(id, role).await?;
    work.commit().await?;
    Ok(ok())
}
