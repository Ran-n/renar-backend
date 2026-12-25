/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.863760
+ Revised: 	2026/12/25 16:38:29.007213
*/

//! What only a series' page has.

use serde::Serialize;

use super::Extra;
use crate::read::{self, Entry, Malformed, Read};

/// A season as the page lists it.
#[derive(Debug, Serialize)]
pub struct Season {
    #[serde(rename = "season")]
    number: i64,
    name: String,
    episode_count: i64,
    air_date: Option<String>,
}

/// The mean of the runtimes it names, else that of the last episode.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a series has a handful of runtimes, of minutes"
)]
fn runtime(entry: &Entry) -> Read<Option<i64>> {
    let named = match read::filled(entry, "episode_run_time") {
        None => &[],
        Some(_) => read::list(entry, "episode_run_time")?,
    };
    if named.is_empty() {
        let last = read::filled(entry, "last_episode_to_air");
        let last = last.map(|last| {
            last.as_object()
                .ok_or_else(|| Malformed::at("last_episode"))
        });
        let runtime = last.transpose()?.map(|last| read::whole(last, "runtime"));
        return Ok(runtime
            .transpose()?
            .flatten()
            .filter(|minutes| *minutes != 0));
    }
    let minutes = named.iter().map(serde_json::Value::as_f64);
    let sum = minutes.sum::<Option<f64>>();
    let sum = sum.ok_or_else(|| Malformed::at("episode_run_time"))?;
    Ok(Some((sum / named.len() as f64).round_ties_even() as i64))
}

/// A season; none for the specials.
fn season(entry: &Entry) -> Read<Option<Season>> {
    if !entry.contains_key("season_number") {
        return Ok(None);
    }
    let season = read::whole(entry, "season_number")?;
    let season = season.ok_or_else(|| Malformed::at("season_number"))?;
    if season <= 0 {
        return Ok(None);
    }
    let name = read::text(entry, "name")?;
    Ok(Some(Season {
        number: season,
        name: name.map_or_else(|| format!("Season {season}"), str::to_owned),
        episode_count: read::whole(entry, "episode_count")?.unwrap_or(0),
        air_date: read::text(entry, "air_date")?.map(str::to_owned),
    }))
}

/// What only a series has; the rest is empty.
pub(super) fn show(entry: &Entry) -> Read<Extra> {
    let last = read::text(entry, "last_air_date")?;
    let seasons = read::entries(entry, ("seasons", usize::MAX))?;
    let seasons = seasons.into_iter().map(season);
    let seasons: Read<Vec<Season>> = seasons.filter_map(Result::transpose).collect();
    Ok(Extra {
        runtime_minutes: runtime(entry)?,
        total_episodes: read::whole(entry, "number_of_episodes")?,
        total_seasons: read::whole(entry, "number_of_seasons")?,
        show_status: read::text(entry, "status")?.map(str::to_owned),
        last_air_year: last.and_then(read::year),
        seasons: Some(seasons?),
        ..Extra::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::show;

    #[test]
    fn specials_are_left_out_and_runtimes_are_averaged_to_the_even_minute() {
        let entry = json!({
            "episode_run_time": [44, 45],
            "seasons": [{"season_number": 0, "name": "Specials"}, {"season_number": 1}],
            "last_air_date": "2020-05-06",
        });
        let show = show(entry.as_object().expect("an object")).expect("a series");
        assert_eq!(
            (show.runtime_minutes, show.last_air_year),
            (Some(44), Some(2020))
        );
        let seasons = serde_json::to_value(show.seasons).expect("JSON");
        assert_eq!(
            seasons,
            json!([{"season": 1, "name": "Season 1", "episode_count": 0, "air_date": null}])
        );
    }

    #[test]
    fn a_runtime_that_isnt_a_number_spoils_the_page() {
        let entry = json!({"episode_run_time": ["long"]});
        assert!(show(entry.as_object().expect("an object")).is_err());
    }
}
