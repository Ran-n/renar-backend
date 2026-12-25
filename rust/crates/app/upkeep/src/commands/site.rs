/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:03.504660
+ Revised: 	2026/12/25 20:06:23.662434
*/

//! `site-setting`, `site-premium` and `legal-notices-send`: what holds for the whole site.

use renar_api_panel::quoted;
use serde_json::Value;

use super::arguments::Options;
use super::switches::{SEEN_SOON, state};
use super::{Called, Command, Refusal, Said, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "site-setting",
        takes: "[NAME [VALUE]]",
        about: "Show the site settings, or change one.",
        work: |called| Box::pin(setting(called)),
    },
    Command {
        name: "site-premium",
        takes: "[FEATURE [on|off]]",
        about: "Show the premium perks, or switch one on or off for everyone.",
        work: |called| Box::pin(premium(called)),
    },
    Command {
        name: "legal-notices-send",
        takes: "--owner-approved",
        about: "Tell every account not told yet that the legal texts changed.",
        work: |called| Box::pin(send_legal_notices(called)),
    },
];

/// A setting as the Python command writes it.
fn written(value: &Value) -> String {
    match value {
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::String(text) => text.clone(),
        Value::Array(entries) => entries.iter().map(written).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

async fn stored(called: &Called) -> Result<Vec<(&'static str, String)>, Refusal> {
    let settings = called.acting().await?.settings().await?;
    let settings = settings.into_iter();
    Ok(settings
        .map(|(name, value)| (name, written(&value)))
        .collect())
}

/// One of them, as it is now.
async fn stored_one(called: &Called, name: &str) -> Result<String, Refusal> {
    let settings = stored(called).await?;
    let found = settings.into_iter().find(|(known, _)| *known == name);
    let none = || refused(format!("no site setting is called {}", quoted(name)));
    found.map(|(_, value)| value).ok_or_else(none)
}

async fn setting(called: Called) -> Said {
    let [name, value] = called.at_most()?;
    let Some(name) = name else {
        let settings = stored(&called).await?;
        let lines = settings
            .iter()
            .map(|(name, value)| format!("{name} = {value}"));
        return Ok(lines.collect::<Vec<_>>().join("\n"));
    };
    let before = stored_one(&called, name).await?;
    let Some(value) = value else {
        return Ok(format!("{name} = {before}"));
    };
    called.acting().await?.change_setting(name, value).await?;
    let now = stored_one(&called, name).await?;
    if now == before {
        return Ok(format!("{name} = {now} (unchanged)"));
    }
    Ok(format!("{name} = {now}\n{SEEN_SOON}"))
}

async fn perks(called: &Called, only: Option<&str>) -> Said {
    let perks = called.acting().await?.perks().await?;
    let perks = perks
        .iter()
        .filter(|(name, _)| only.is_none_or(|only| *name == only));
    let line =
        |(name, is_on): &(&str, bool)| format!("{name} = {}", if *is_on { "on" } else { "off" });
    let lines: Vec<String> = perks.map(line).collect();
    if lines.is_empty() {
        return Err(refused("Unknown premium feature"));
    }
    Ok(lines.join("\n"))
}

async fn premium(called: Called) -> Said {
    let [feature, to] = called.at_most()?;
    let to = to.map(state).transpose()?;
    let (Some(feature), Some(to)) = (feature, to) else {
        return perks(&called, feature).await;
    };
    called.acting().await?.switch_perk(feature, to).await?;
    let now = perks(&called, Some(feature)).await?;
    Ok(format!("{now}\n{SEEN_SOON}"))
}

const APPROVAL: Options = Options {
    switches: &["--owner-approved"],
    values: &[],
};

async fn send_legal_notices(called: Called) -> Said {
    let given = called.read(APPROVAL)?;
    let [] = given.at_most()?;
    if !given.has("--owner-approved") {
        let why = "confirm the owner approved the text with --owner-approved";
        return Err(refused(why));
    }
    Ok(called.acting().await?.tell_everyone_now().await?)
}
