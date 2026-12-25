/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.102074
+ Revised: 	2026/12/25 21:08:14.382492
*/

//! Whom the account blocks and follows. The blocks come first, so nobody is followed across one.
//! Who follows it isn't restored: that is for them to choose.

use chrono::{DateTime, Utc};
use renar_model_auth::username_key;
use renar_model_guard::is_nobodys;
use serde_json::Value;

use super::Import;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::values::{Row, past, plain, rows};

const NO_BLOCK: &str = "blocks of an account that is gone, renamed or the user's own";
const NO_FOLLOW: &str =
    "follows of an account that is gone, renamed, blocked, suspended or the user's own";

/// The account of a name, unless it is the import's own.
async fn other(import: &Import<'_>, name: Option<&Value>) -> Result<Option<i32>, Refusal> {
    let name = plain(name.and_then(Value::as_str).unwrap_or_default());
    if name.is_empty() || is_nobodys(&name) {
        return Ok(None);
    }
    let mut work = import.begin().await?;
    let found = work.account_by_key(&username_key(&name)).await?;
    let found = found.map(|account| account.id);
    Ok(found.filter(|id| *id != import.user))
}

/// Blocks an account. None when it was deleted meanwhile, else whether it wasn't blocked yet.
async fn block(
    import: &Import<'_>,
    (user, made): (i32, Option<DateTime<Utc>>),
) -> Result<Option<bool>, Refusal> {
    let mut work = import.begin().await?;
    work.lock_pair(import.user, user).await?;
    match work.restore_block((import.user, user), made).await {
        Ok(is_new) => {
            work.commit().await?;
            Ok(Some(is_new))
        }
        Err(failure) if failure.is_conflict() => {
            drop(work);
            import.require_account(&mut import.begin().await?).await?;
            Ok(None)
        }
        Err(failure) => Err(failure.into()),
    }
}

async fn restore_blocks(import: &mut Import<'_>, social: &Row) -> Result<(), Refusal> {
    let mut dropped = Tally::default();
    for row in rows(social.get("blocked_users")) {
        let made = past(row.get("blocked_at"));
        let blocked = match other(import, row.get("username")).await? {
            Some(user) => block(import, (user, made)).await?,
            None => None,
        };
        match blocked {
            Some(is_new) => import.summary.blocks += usize::from(is_new),
            None => dropped.drop_one(NO_BLOCK),
        }
    }
    dropped.log(import.user, "block list");
    Ok(())
}

/// Follows an account as the app does. None when it can't be followed, else whether it wasn't
/// yet.
async fn follow(import: &Import<'_>, user: i32) -> Result<Option<bool>, Refusal> {
    let mut work = import.begin().await?;
    // Of a block made at the same moment, either it is seen here or it takes this follow away.
    work.lock_pair(import.user, user).await?;
    if work.is_hidden(import.user, user).await? {
        return Ok(None);
    }
    match work.restore_follow(import.user, user).await {
        Ok(is_new) => {
            work.commit().await?;
            Ok(Some(is_new))
        }
        Err(failure) if failure.is_conflict() => {
            drop(work);
            import.require_account(&mut import.begin().await?).await?;
            Ok(None)
        }
        Err(failure) => Err(failure.into()),
    }
}

async fn restore_follows(import: &mut Import<'_>, social: &Row) -> Result<(), Refusal> {
    let following = social.get("following").and_then(Value::as_array);
    let following = following.map(Vec::as_slice).unwrap_or_default();
    import.reporter.stage("Restoring follows", following.len());
    let mut dropped = Tally::default();
    for (place, name) in following.iter().enumerate() {
        if (place + 1).is_multiple_of(50) {
            import.reporter.done(place + 1);
        }
        let followed = match other(import, Some(name)).await? {
            Some(user) => follow(import, user).await?,
            None => None,
        };
        match followed {
            Some(true) => import.summary.follows += 1,
            Some(false) => import.summary.follows_skipped += 1,
            None => {
                dropped.drop_one(NO_FOLLOW);
                import.summary.follows_skipped += 1;
            }
        }
    }
    dropped.log(import.user, "follows");
    Ok(())
}

/// Restores the blocks and the follows.
pub async fn restore(import: &mut Import<'_>, social: &Row) -> Result<(), Refusal> {
    restore_blocks(import, social).await?;
    restore_follows(import, social).await
}
