/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:39.418013
+ Revised: 	2026/12/25 18:39:39.418013
*/

//! `badge-backfill`: the badges people had already earned when badges arrived, or after a rule
//! changed. They land on the shelf with their real dates, seen already, and nobody is told. It can
//! be run again.

use std::collections::BTreeMap;

use renar_api_shared::App;
use renar_api_statistics::badges::{Telling, evaluate};

use super::{Called, Refusal, Said, number, refused};

/// The accounts asked for: one, or all.
async fn accounts(app: &App, only: Option<i32>) -> Result<Vec<i32>, Refusal> {
    let Some(id) = only else {
        return Ok(app.database.account_ids().await?);
    };
    match app.database.begin().await?.account(id).await? {
        Some(_) => Ok(vec![id]),
        None => Err(refused(format!("no account has the id {id}"))),
    }
}

/// How many of each badge were added, and the accounts that failed.
#[derive(Default)]
struct Count {
    added: BTreeMap<String, usize>,
    failed: Vec<String>,
}

/// One account at a time: a library of thousands is read whole to work out its badges.
async fn award(app: &App, accounts: &[i32]) -> Count {
    let mut count = Count::default();
    for id in accounts {
        match evaluate(&app.database, *id, Telling::Nothing).await {
            Ok(awards) => {
                for award in awards {
                    let code = award.badge.code.to_string();
                    *count.added.entry(code).or_default() += 1;
                }
            }
            Err(failure) => {
                tracing::error!("badge backfill: user={id} failed: {failure}");
                count.failed.push(id.to_string());
            }
        }
    }
    count
}

pub async fn backfill(mut called: Called) -> Said {
    let only = if called.take("--user") {
        let [id] = called.at_most()?;
        Some(number("--user", id)?)
    } else {
        let [] = called.at_most()?;
        None
    };
    let accounts = accounts(&called.app, only).await?;
    let Count { added, failed } = award(&called.app, &accounts).await;
    let (all, wrong) = (accounts.len(), failed.len());
    let tiers: usize = added.values().sum();
    tracing::info!(
        "badge backfill: {} accounts, {tiers} tiers added",
        all - wrong
    );
    if wrong > 0 {
        let ids = failed.join(", ");
        return Err(refused(format!(
            "{wrong} of {all} accounts failed (ids {ids}); the others are done"
        )));
    }
    if added.is_empty() {
        return Ok("No new badges.".to_owned());
    }
    let lines = added.iter().map(|(code, count)| format!("{code}: {count}"));
    Ok(lines.collect::<Vec<_>>().join("\n"))
}
