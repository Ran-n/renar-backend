/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:26:01.899621
+ Revised: 	2026/12/26 01:26:01.899621
*/

//! What a change of the settings is held against beside the bounds of each: the others, and what
//! the page it comes from was loaded with.

use renar_platform_database::panel::StoredSettings;
use serde_json::Value;

use super::fields::{NAMES, bounds};

const SOFT: &str = "rate_limit_per_minute";
const FLOOD: &str = "flood_ban_per_minute";

/// Refuses a changed limit below its least, and a flood ban that isn't above the soft limit: it
/// would ban whoever that one only slows down. What is stored like that already is no reason to
/// refuse any other change.
pub fn check_limits(
    changed: &[(&'static str, Value)],
    stored: &StoredSettings,
) -> Result<(), String> {
    for (name, value) in changed {
        let (least, _) = bounds(name);
        if value.as_i64().is_some_and(|value| value < least) {
            return Err(format!("{name}: the lowest value is {least}"));
        }
    }
    let new = |name| changed.iter().find(|(known, _)| *known == name);
    if new(SOFT).is_none() && new(FLOOD).is_none() {
        return Ok(());
    }
    let number = |name| {
        let value = new(name).map(|(_, value)| value);
        let value = value.or_else(|| stored.get(name));
        value.and_then(Value::as_i64).unwrap_or_default()
    };
    let (soft, flood) = (number(SOFT), number(FLOOD));
    if flood > soft {
        return Ok(());
    }
    Err(format!("{FLOOD} ({flood}) must be above {SOFT} ({soft})"))
}

/// What stands for the settings of the page as they are stored. The page sends every one of them,
/// so it carries this too: saved after somebody else's change, it would undo it.
pub fn fingerprint(stored: &StoredSettings) -> String {
    let mut every = blake3::Hasher::new();
    for name in NAMES {
        let value = stored.get(name).unwrap_or(&Value::Null);
        every.update(format!("{name}={value}\n").as_bytes());
    }
    every.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_settings_of_the_page_change_its_fingerprint() {
        let mut stored = StoredSettings::new();
        let before = fingerprint(&stored);
        stored.insert("premium_themes_enabled".to_owned(), json!(false));
        assert_eq!(fingerprint(&stored), before);
        stored.insert("exempt_ips".to_owned(), json!(["192.0.2.1"]));
        assert_ne!(fingerprint(&stored), before);
    }
}
