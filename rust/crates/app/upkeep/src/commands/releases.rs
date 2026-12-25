/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.244732
+ Revised: 	2026/12/25 20:06:21.497519
*/

//! `app-release-list` and `app-release-delete`. Publishing one is the panel's.

use renar_api_statistics::releases::{ReleaseOut, all_by_platform, delete as remove};

use super::arguments::Options;
use super::{Called, Command, Said, number, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "app-release-list",
        takes: "",
        about: "List the uploaded app releases.",
        work: |called| Box::pin(list(called)),
    },
    Command {
        name: "app-release-delete",
        takes: "ID [--yes]",
        about: "Remove an uploaded app release and its file.",
        work: |called| Box::pin(delete(called)),
    },
];

const DELETE: Options = Options {
    switches: &["--yes"],
    values: &[],
};

const MEGABYTE: i64 = 1024 * 1024;

fn described(release: &ReleaseOut) -> String {
    let tenths = (release.size_bytes * 10 + MEGABYTE / 2) / MEGABYTE;
    let signed = match release.signature {
        Some(_) => "",
        None => "  unsigned",
    };
    format!(
        "{}  {}  id {}  {}.{} MB  uploaded {} UTC{signed}",
        release.platform,
        release.version,
        release.id,
        tenths / 10,
        tenths % 10,
        release.uploaded_at.format("%Y-%m-%d %H:%M"),
    )
}

async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let mut platforms = all_by_platform(&called.app).await?;
    platforms.sort_by(|one, other| one.0.cmp(&other.0));
    let releases = platforms.iter().flat_map(|(_, releases)| releases);
    let lines: Vec<String> = releases.map(described).collect();
    if lines.is_empty() {
        return Ok("No releases uploaded yet.".to_owned());
    }
    Ok(lines.join("\n"))
}

async fn delete(called: Called) -> Said {
    let given = called.read(DELETE)?;
    let [id] = given.at_most()?;
    let id: i64 = number("id", id)?;
    let app = &called.app;
    let platforms = all_by_platform(app).await?;
    let mut releases = platforms.iter().flat_map(|(_, releases)| releases);
    let none = || refused("No such release");
    let release = releases.find(|release| i64::from(release.id) == id);
    let described = described(release.ok_or_else(none)?);
    if !given.has("--yes") {
        called.console.confirm(&id.to_string(), "id")?;
    }
    if !remove(app, id).await? {
        return Err(none());
    }
    tracing::info!("admin=shell deleted app release {id}");
    Ok(format!("Deleted {described}."))
}
