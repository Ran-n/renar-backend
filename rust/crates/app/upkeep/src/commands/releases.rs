/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.244732
+ Revised: 	2026/12/25 18:37:27.244732
*/

//! `app-release-list` and `app-release-delete`. Publishing one is the panel's.

use renar_api_statistics::releases::{ReleaseOut, all_by_platform, delete as remove};

use super::{Called, Said, number, refused};

/// Of a megabyte, in bytes.
const TENTH: i64 = 1024 * 1024 / 10;

fn described(release: &ReleaseOut) -> String {
    let tenths = (release.size_bytes + TENTH / 2) / TENTH;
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

pub async fn list(called: Called) -> Said {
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

pub async fn delete(mut called: Called) -> Said {
    let is_sure = called.take("--yes");
    let [id] = called.at_most()?;
    let id: i64 = number("id", id)?;
    let app = &called.app;
    let platforms = all_by_platform(app).await?;
    let mut releases = platforms.iter().flat_map(|(_, releases)| releases);
    let none = || refused("No such release");
    let release = releases.find(|release| i64::from(release.id) == id);
    let described = described(release.ok_or_else(none)?);
    if !is_sure {
        called.console.confirm(&id.to_string(), "id")?;
    }
    if !remove(app, id).await? {
        return Err(none());
    }
    tracing::info!("admin=shell deleted app release {id}");
    Ok(format!("Deleted {described}."))
}
