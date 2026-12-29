/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:25:11.457884
+ Revised: 	2026/12/29 16:25:11.457884
*/

//! `leak-list`, `leak-open` and `leak-refuse`: the panel's page of the episodes that got out before their
//! air date.

use renar_platform_database::leaks::{EpisodeKey, ListedLeak};

use super::{Acting, Called, Command, Refusal, Said, needed, number};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "leak-list",
        takes: "",
        about: "List the episodes that got out before their air date: those that wait for a decision and those that are open.",
        work: |called| Box::pin(list(called)),
    },
    Command {
        name: "leak-open",
        takes: "SERIES SEASON EPISODE",
        about: "Count an episode as out from now on, for whoever shows leaks. SERIES is its number, or its name in quotes.",
        work: |called| Box::pin(open(called)),
    },
    Command {
        name: "leak-refuse",
        takes: "SERIES SEASON EPISODE",
        about: "Refuse a leak that waits, or close one that is open. What was watched stays; the badges it gave go.",
        work: |called| Box::pin(refuse(called)),
    },
];

fn described(leak: &ListedLeak) -> String {
    let state = if leak.opened_at.is_some() {
        "open"
    } else {
        "waiting"
    };
    let day = leak.air_date;
    let day = day.map_or_else(|| "no date".to_owned(), |day| day.to_string());
    let (id, season, number) = (leak.title_id, leak.season, leak.number);
    let (title, seen) = (&leak.title, leak.first_seen_at.format("%Y-%m-%d %H:%M"));
    format!("{state}  {id} S{season:02}E{number:02}  {title}  airs {day}  first seen {seen} UTC")
}

async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let leaks = called.acting().await?.leaks().await?;
    if leaks.is_empty() {
        return Ok("No leak waits or is open.".to_owned());
    }
    let lines: Vec<String> = leaks.iter().map(described).collect();
    Ok(lines.join("\n"))
}

/// The operator and the episode that the arguments name.
async fn meant(called: &Called) -> Result<(Acting<'_>, EpisodeKey), Refusal> {
    let [series, season, episode] = called.at_most()?;
    let series = needed("series", series)?;
    let (season, episode) = (number("season", season)?, number("episode", episode)?);
    let acting = called.acting().await?;
    let key = EpisodeKey {
        title_id: acting.series(series).await?,
        season,
        number: episode,
    };
    Ok((acting, key))
}

async fn open(called: Called) -> Said {
    let (acting, key) = meant(&called).await?;
    acting.open_leak(key).await?;
    Ok(format!("{} is open.", named(key)))
}

async fn refuse(called: Called) -> Said {
    let (acting, key) = meant(&called).await?;
    acting.refuse_leak(key).await?;
    Ok(format!("{} is refused.", named(key)))
}

fn named(key: EpisodeKey) -> String {
    let (id, season, number) = (key.title_id, key.season, key.number);
    format!("Title {id} S{season:02}E{number:02}")
}
