/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:26.844625
+ Revised: 	2026/12/28 00:57:26.623398
*/

//! Deleting the accounts whose time is over, and what is kept of deleted ones for a while.

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::{ApiError, App, patiently};
use renar_api_transfers::delete_export;
use renar_platform_database::Failure;
use renar_platform_database::upkeep::Leaving;

use crate::lasting::to_its_end;
use crate::run::{Done, Failed};

/// Half a year, as the privacy policy says.
const DECISIONS_KEPT: TimeDelta = TimeDelta::days(183);
/// Sign-ins and daily counts of requests, as the privacy policy says: a year and what it takes to
/// compare it with the one before.
const ACTIVITY_KEPT: TimeDelta = TimeDelta::days(400);
/// Mailed codes, once they can't be used any more.
const CODES_KEPT: TimeDelta = TimeDelta::days(1);

fn days_ago(days: i32) -> DateTime<Utc> {
    Utc::now() - TimeDelta::days(days.into())
}

/// Deletes one account, if its time is still over. Gives the pictures that were only its.
async fn remove(app: &App, id: i32, why: Leaving) -> Result<Option<Vec<i32>>, ApiError> {
    let mut work = app.database.begin_giving_way().await?;
    if !work.hold_leaving(id, why).await? {
        return Ok(None);
    }
    if work.is_last_admin(id).await? {
        let reason = "nobody else is an admin of the panel".to_owned();
        return Err(ApiError::Crash(reason));
    }
    let pictures = work.remove_account(id).await?;
    work.commit().await?;
    Ok(Some(pictures))
}

/// The same with its pictures and its export. Whether it went.
async fn delete(app: App, id: i32, why: Leaving) -> Result<bool, ApiError> {
    let Some(pictures) = patiently(|| remove(&app, id, why)).await? else {
        return Ok(false);
    };
    app.drop_pictures(pictures).await;
    delete_export(&app, id).await;
    tracing::info!("deleted account id={id}");
    Ok(true)
}

/// Deletes every account whose time is over. One that can't be deleted keeps no other, but the
/// run counts as failed.
async fn delete_all(app: &App, why: Leaving) -> Result<usize, Failed> {
    let leaving = app.database.begin().await?.leaving_accounts(why).await?;
    let (mut deleted, mut failed) = (0, Vec::new());
    for id in leaving {
        match to_its_end(app, delete(app.clone(), id, why)).await {
            Some(Ok(is_gone)) => deleted += usize::from(is_gone),
            problem => {
                tracing::error!("account id={id} can't be deleted: {problem:?}");
                failed.push(id);
            }
        }
    }
    if failed.is_empty() {
        return Ok(deleted);
    }
    let text = format!("accounts not deleted: {failed:?}; {deleted} deleted");
    Err(Failed::Told(text))
}

/// Deletes the accounts that never confirmed their address, so nobody holds a name for ever with
/// one that isn't theirs. And forgets the codes that nobody can use any more.
pub async fn drop_unconfirmed(app: App) -> Done {
    let before = days_ago(app.site().unconfirmed_account_cleanup_days);
    let deleted = delete_all(&app, Leaving::NeverConfirmed(before)).await;
    // One that can't be deleted keeps no codes.
    let codes = app.database.forget_codes(Utc::now() - CODES_KEPT).await?;
    Ok(format!(
        "{} accounts removed, {codes} codes forgotten",
        deleted?
    ))
}

/// The number, or a note in the log of what failed.
fn counted<T>(app: &App, what: &str, done: Result<T, Failed>) -> Option<T> {
    done.inspect_err(|failed| {
        if let Failed::Database(failure) = failed {
            app.database.heal(failure);
        }
        tracing::error!("account purge: {what} failed: {failed}");
    })
    .ok()
}

/// Deletes the accounts whose owners asked for it long enough ago, the names of deleted ones that
/// may be taken again, old decisions, and old sign-ins and counts of requests. One of them that fails
/// holds no other up.
pub async fn purge(app: App) -> Done {
    let site = app.site();
    let asked = Leaving::Asked(days_ago(site.deletion_grace_days));
    let accounts = counted(&app, "accounts", delete_all(&app, asked).await);
    let names = app
        .database
        .forget_released_names(days_ago(site.username_cooldown_days));
    let names = counted(&app, "names", names.await.map_err(Failed::from));
    let decisions = app.database.forget_decisions(Utc::now() - DECISIONS_KEPT);
    let decisions: Result<u64, Failure> = decisions.await;
    let decisions = counted(&app, "decisions", decisions.map_err(Failed::from));
    let activity = app.database.forget_activity(Utc::now() - ACTIVITY_KEPT);
    let activity = counted(&app, "activity", activity.await.map_err(Failed::from));
    let (Some(accounts), Some(names), Some(decisions), Some((logins, days))) =
        (accounts, names, decisions, activity)
    else {
        return Err(Failed::Told("a part of it failed".to_owned()));
    };
    Ok(format!(
        "{accounts} accounts removed, {names} released usernames forgotten, \
         {decisions} moderation decisions deleted, {logins} sign-ins and {days} days of requests \
         forgotten"
    ))
}
