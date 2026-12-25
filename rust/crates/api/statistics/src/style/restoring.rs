/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.573224
+ Revised: 	2026/12/25 19:45:11.664836
*/

//! The colours of a profile that an import brings back, held to the rules `PATCH /premium/style`
//! holds them to. Whoever calls this has checked that the account may have colours at all.

use renar_api_shared::Fields;
use renar_platform_database::statistics::{Json, Style};
use serde_json::{Map, Value};

use super::colors::Changes;

/// The colour or the map of colours of this name, if it can be used.
fn usable(profile: &Map<String, Value>, name: &str) -> Option<Value> {
    let value = profile.get(name).filter(|value| !value.is_null())?;
    let alone = Map::from_iter([(name.to_owned(), value.clone())]);
    if Changes::read(Fields::of_object(alone)).is_err() {
        tracing::info!("import: profile setting {name} skipped, not a valid value");
        return None;
    }
    Some(value.clone())
}

/// A map of colours takes the place of the one there is; it isn't laid over it.
fn map(profile: &Map<String, Value>, name: &str) -> Option<Json<Value>> {
    let Value::Object(colors) = usable(profile, name)? else {
        return None;
    };
    let chosen = colors.into_iter().filter(|(_, color)| !color.is_null());
    Some(Json(Value::Object(chosen.collect())))
}

/// The account's colours with those of a file's profile in their place. What the file lacks, or
/// has wrong, stays as it is.
#[must_use]
pub fn restored_style(profile: &Map<String, Value>, stored: &Style) -> Style {
    let one = |name, stored: &Option<String>| match usable(profile, name) {
        Some(Value::String(color)) => Some(color),
        _ => stored.clone(),
    };
    Style {
        ring_color: one("ring_color", &stored.ring_color),
        name_color: one("name_color", &stored.name_color),
        home_season_color: one("home_season_color", &stored.home_season_color),
        home_series_color: one("home_series_color", &stored.home_series_color),
        countdown_colors: map(profile, "countdown_colors")
            .or_else(|| stored.countdown_colors.clone()),
        status_colors: map(profile, "status_colors").or_else(|| stored.status_colors.clone()),
    }
}
