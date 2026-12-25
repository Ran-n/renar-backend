/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.787457
+ Revised: 	2026/12/25 17:24:59.751383
*/

//! The body of a change of colours, and what it makes of the stored ones.

use renar_api_shared::{ApiError, Fields, Given, Problem, Rule, Text};
use renar_platform_database::statistics::Json;
use renar_platform_database::statistics::Style;
use serde_json::{Map, Value};

/// The countdowns, by how near.
const TIERS: [&str; 4] = ["urgent", "soon", "later", "past"];
const STATUSES: [&str; 5] = [
    "want_to_watch",
    "watching",
    "completed",
    "dropped",
    "paused",
];
const NOT_A_COLOR: &str = "Color must be a hex value like #rrggbb";

fn is_hex(text: &str) -> bool {
    let digits = text.strip_prefix('#').unwrap_or_default();
    digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn color() -> Text {
    Text::any().then(|given| {
        if is_hex(given) {
            Ok(())
        } else {
            Err(NOT_A_COLOR.to_owned())
        }
    })
}

/// Colours by key, patched one key at a time: a null clears that key.
struct ByKey {
    known: &'static [&'static str],
    /// What a key is called when it isn't known.
    what: &'static str,
}

/// The keys of a patch, in the order sent.
type Keys = Vec<(String, Option<String>)>;

fn keys(given: &Value) -> Result<Keys, Vec<Problem>> {
    let Value::Object(members) = given else {
        let msg = "Input should be a valid dictionary";
        return Err(vec![Problem::new("dict_type", msg, given.clone())]);
    };
    let (mut read, mut problems) = (Vec::new(), Vec::new());
    for (key, color) in members {
        match color {
            Value::Null => read.push((key.clone(), None)),
            Value::String(text) => read.push((key.clone(), Some(text.clone()))),
            other => {
                let msg = "Input should be a valid string";
                let problem = Problem::new("string_type", msg, other.clone());
                problems.push(problem.under(key.as_str()));
            }
        }
    }
    if problems.is_empty() {
        Ok(read)
    } else {
        Err(problems)
    }
}

impl Rule for ByKey {
    type Out = Keys;

    fn read(&self, given: &Value) -> Result<Keys, Vec<Problem>> {
        let read = keys(given)?;
        let refused = |reason: &str| vec![Problem::refused(reason, given.clone())];
        for (key, color) in &read {
            if !self.known.contains(&key.as_str()) {
                return Err(refused(&format!("Unknown {}: {key}", self.what)));
            }
            if color.as_deref().is_some_and(|color| !is_hex(color)) {
                return Err(refused(NOT_A_COLOR));
            }
        }
        Ok(read)
    }
}

/// What a body asks for. A field left out stays as it is.
pub struct Changes {
    /// The ring, the name, a season's progress and a series's.
    single: [Given<String>; 4],
    countdown: Given<Keys>,
    status: Given<Keys>,
}

/// The stored map with a patch over it; null or nothing left clears it. A map that ends as it
/// was keeps its column as it was, empty or null.
fn merged(stored: Option<&Json<Value>>, patch: &Given<Keys>) -> Option<Json<Value>> {
    let old = stored.map(|map| &map.0).filter(|map| !map.is_null());
    let new = match patch {
        Given::Absent => return stored.cloned(),
        Given::Null => None,
        Given::Value(patch) => {
            let mut map = old.and_then(Value::as_object).cloned().unwrap_or_default();
            for (key, color) in patch {
                map.insert(key.clone(), color.clone().map_or(Value::Null, Value::from));
            }
            let kept: Map<_, _> = map
                .into_iter()
                .filter(|(_, color)| !color.is_null())
                .collect();
            (!kept.is_empty()).then(|| Value::Object(kept))
        }
    };
    if new.as_ref() == old {
        stored.cloned()
    } else {
        Some(Json(new.unwrap_or(Value::Null)))
    }
}

fn set(stored: Option<&String>, change: &Given<String>) -> Option<String> {
    match change {
        Given::Absent => stored.cloned(),
        Given::Null => None,
        Given::Value(color) => Some(color.clone()),
    }
}

impl Changes {
    /// Reads a body.
    ///
    /// # Errors
    ///
    /// Everything that is wrong with it.
    pub fn read(mut fields: Fields) -> Result<Self, ApiError> {
        let single = [
            "ring_color",
            "name_color",
            "home_season_color",
            "home_series_color",
        ]
        .map(|name| fields.given(name, &color()));
        let tiers = ByKey {
            known: &TIERS,
            what: "countdown tier",
        };
        let countdown = fields.given("countdown_colors", &tiers);
        let statuses = ByKey {
            known: &STATUSES,
            what: "status",
        };
        let status = fields.given("status_colors", &statuses);
        fields.finish()?;
        Ok(Self {
            single,
            countdown,
            status,
        })
    }

    /// Whether the body names no colour at all.
    pub fn is_empty(&self) -> bool {
        self.single.iter().all(|one| *one == Given::Absent)
            && self.countdown == Given::Absent
            && self.status == Given::Absent
    }

    /// The colours after the change.
    pub fn applied(&self, stored: &Style) -> Style {
        let [ring, name, season, series] = &self.single;
        Style {
            ring_color: set(stored.ring_color.as_ref(), ring),
            name_color: set(stored.name_color.as_ref(), name),
            home_season_color: set(stored.home_season_color.as_ref(), season),
            home_series_color: set(stored.home_series_color.as_ref(), series),
            countdown_colors: merged(stored.countdown_colors.as_ref(), &self.countdown),
            status_colors: merged(stored.status_colors.as_ref(), &self.status),
        }
    }
}
