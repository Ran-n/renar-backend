/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.298426
+ Revised: 	2026/12/29 17:07:22.308095
*/

//! The settings of a profile that an import brings back, held to the rules `PATCH /auth/profile`
//! holds them to: its file may be edited, or from a time the account was premium.

use renar_api_shared::Fields;
use renar_platform_database::{Account, Perks, Preferences};
use serde_json::{Map, Value};

use super::wishes::Wishes;

const RESTORED: [&str; 8] = [
    "language",
    "show_original_titles",
    "theme",
    "home_hero_enabled",
    "home_on_launch",
    "home_progress_style",
    "episode_label_style",
    "shows_leaks",
];

/// Whether the account may choose this by itself.
fn is_allowed(name: &str, value: &Value, (account, perks): (&Account, &Perks)) -> bool {
    let alone = Map::from_iter([(name.to_owned(), value.clone())]);
    let Ok(wishes) = Wishes::read(Fields::of_object(alone)) else {
        tracing::info!("import: profile setting {name} skipped, not a valid value");
        return false;
    };
    let is_free = wishes.require_premium(account, perks).is_ok();
    if !is_free {
        tracing::info!("import: profile setting {name} skipped, it needs premium");
    }
    is_free
}

/// What of a file's profile the account may have today. The rest stays as it is.
#[must_use]
pub fn restored_preferences(
    profile: &Map<String, Value>,
    (account, perks): (&Account, &Perks),
) -> Preferences {
    let given = RESTORED.into_iter().filter_map(|name| {
        let value = profile.get(name).filter(|value| !value.is_null())?;
        is_allowed(name, value, (account, perks)).then(|| (name.to_owned(), value.clone()))
    });
    let allowed: Map<String, Value> = given.collect();
    let wishes = Wishes::read(Fields::of_object(allowed));
    wishes.map(|wishes| wishes.preferences).unwrap_or_default()
}
