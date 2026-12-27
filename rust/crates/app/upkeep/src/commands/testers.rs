/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.400344
+ Revised: 	2026/12/27 21:29:39.453728
*/

//! `tester-add`, `tester-list` and `tester-remove`: the closed test. The addresses are shown, never
//! logged.

use renar_api_panel::quoted;
use renar_api_shared::{Email, Rule};
use renar_model_auth::{normalize_email, strip, typed_email};
use renar_platform_database::upkeep::{Invited, Tester};
use serde_json::Value;

use super::arguments::Options;
use super::{Called, Command, Refusal, Said, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "tester-add",
        takes: "EMAIL...",
        about: "Give closed-test testers lifetime premium and the tester mark.",
        work: |called| Box::pin(add(called)),
    },
    Command {
        name: "tester-list",
        takes: "",
        about: "List the testers and the addresses still waiting.",
        work: |called| Box::pin(list(called)),
    },
    Command {
        name: "tester-remove",
        takes: "EMAIL",
        about: "Take an address off the tester list, or the mark off its account.",
        work: |called| Box::pin(remove(called)),
    },
];

fn checked(typed: &str) -> Result<String, Refusal> {
    let read = Email.read(&Value::from(strip(typed)));
    let why = format!(
        "{} is not an e-mail address; nothing changed",
        quoted(typed)
    );
    read.map_err(|_| refused(why))
}

async fn add(called: Called) -> Said {
    let given = called.read(Options::default())?;
    // All are looked at before any is added.
    let addresses = given.all("email")?.iter().map(|typed| checked(typed));
    let addresses = addresses.collect::<Result<Vec<_>, _>>()?;
    let mut lines = Vec::with_capacity(addresses.len());
    for address in &addresses {
        let email = normalize_email(address);
        let became = match called.app.database.invite_tester(&email).await? {
            Invited::Waiting => "waiting for its account",
            Invited::Granted => "has the tester perks now",
            Invited::Already => "had the tester perks already",
        };
        lines.push(format!("{address}: {became}"));
    }
    tracing::info!("admin=shell added {} tester address(es)", lines.len());
    Ok(lines.join("\n"))
}

async fn remove(called: Called) -> Said {
    let given = called.read(Options::default())?;
    let email = given.only("email")?;
    let database = &called.app.database;
    // One listed by an older version may be none by the rule of today.
    let stored = typed_email(email).unwrap_or_else(|| normalize_email(email));
    if !database.withdraw_tester(&stored).await? {
        return Err(refused("no tester has that address"));
    }
    tracing::info!("admin=shell removed a tester address");
    Ok(format!(
        "{email}: no longer a tester. Premium already given stays; user-premium --revoke takes it."
    ))
}

async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let testers = called.app.database.testers().await?;
    if testers.is_empty() {
        return Ok("No testers yet. Add one with: tester-add <e-mail>".to_owned());
    }
    let line = |tester| match tester {
        Tester::Joined(email, name, since) => {
            format!("{email}  {name}  since {}", since.format("%Y-%m-%d"))
        }
        Tester::Waiting(email, since) => {
            format!("{email}  waiting since {}", since.format("%Y-%m-%d"))
        }
    };
    let lines: Vec<String> = testers.into_iter().map(line).collect();
    Ok(lines.join("\n"))
}
