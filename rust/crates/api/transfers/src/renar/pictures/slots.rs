/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.917285
+ Revised: 	2026/12/25 19:45:12.590973
*/

//! The places a file names pictures for.

use renar_model_titles::Kind;
use renar_platform_pictures::{AVATAR, BACKDROP, BACKGROUND, Fit, POSTER};
use serde_json::Value;

use crate::values::{Row, episode, is_something, rows, season};

/// The most pictures one import restores.
const MOST: usize = 5000;

/// Where a picture goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// Beside the account's name.
    Avatar,
    /// Behind its profile.
    Background,
    /// In place of an entry's poster.
    Poster(i32),
    /// In place of its backdrop.
    Backdrop(i32),
    /// In place of an episode's: the entry, the season and the episode.
    Still(i32, (i32, i32)),
}

impl Place {
    /// The entry it belongs to.
    #[must_use]
    pub const fn entry(self) -> Option<i32> {
        match self {
            Self::Avatar | Self::Background => None,
            Self::Poster(entry) | Self::Backdrop(entry) | Self::Still(entry, _) => Some(entry),
        }
    }

    /// The most a picture there is kept at.
    #[must_use]
    pub const fn fit(self) -> Fit {
        match self {
            Self::Avatar => AVATAR,
            Self::Background => BACKGROUND,
            Self::Poster(_) => POSTER,
            Self::Backdrop(_) | Self::Still(..) => BACKDROP,
        }
    }

    /// The size it is fetched in from the catalogue.
    #[must_use]
    pub const fn size(self) -> &'static str {
        match self {
            Self::Avatar | Self::Poster(_) => "w500",
            Self::Background => "w1280",
            Self::Backdrop(_) => "w780",
            Self::Still(..) => "original",
        }
    }
}

/// A place and what the file calls the picture that goes there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub place: Place,
    pub name: String,
}

/// The places a file names, no more than an import fills.
#[derive(Debug, Default)]
pub struct Slots {
    kept: Vec<Slot>,
    too_many: usize,
}

impl Slots {
    /// Those of the account itself.
    #[must_use]
    pub fn of_profile(profile: &Row) -> Self {
        let mut slots = Self::default();
        slots.add(Place::Avatar, profile.get("avatar"));
        slots.add(Place::Background, profile.get("background"));
        slots
    }

    /// Notes one, if there is a picture for it.
    fn add(&mut self, place: Place, picture: Option<&Value>) {
        if !is_something(picture) {
            return;
        }
        if self.kept.len() == MOST {
            self.too_many += 1;
            return;
        }
        // One that isn't a text names no picture, and is counted as such later.
        let name = picture.and_then(Value::as_str).unwrap_or_default();
        self.kept.push(Slot {
            place,
            name: name.to_owned(),
        });
    }

    /// Those of a row of the library, for the entry it went into.
    pub fn add_entry(&mut self, entry: i32, (kind, row): (Kind, &Row)) {
        self.add(Place::Poster(entry), row.get("poster"));
        self.add(Place::Backdrop(entry), row.get("backdrop"));
        if kind != Kind::Series {
            return;
        }
        for still in rows(row.get("episode_stills")) {
            let numbers = season(still.get("season")).zip(episode(still.get("episode")));
            if let Some(numbers) = numbers {
                self.add(Place::Still(entry, numbers), still.get("image"));
            }
        }
    }

    /// How many the file names.
    #[must_use]
    pub const fn count(&self) -> usize {
        self.kept.len() + self.too_many
    }

    /// Those to fill, and how many more there are.
    #[must_use]
    pub fn kept(self) -> (Vec<Slot>, usize) {
        (self.kept, self.too_many)
    }
}

#[cfg(test)]
mod tests {
    use renar_model_titles::Kind;
    use serde_json::{Value, json};

    use super::{MOST, Place, Slots};
    use crate::values::Row;

    fn row(value: &Value) -> Row {
        value.as_object().cloned().expect("an object")
    }

    #[test]
    fn only_a_series_has_pictures_of_episodes() {
        let stills = json!({"poster": "a", "backdrop": null, "episode_stills": [
            {"season": 1, "episode": 2, "image": "b"},
            {"season": 1, "episode": "2", "image": "b"},
            {"season": 1, "episode": 3, "image": ""},
        ]});
        let mut slots = Slots::default();
        slots.add_entry(7, (Kind::Film, &row(&stills)));
        assert_eq!(slots.count(), 1);
        slots.add_entry(8, (Kind::Series, &row(&stills)));
        let (kept, _) = slots.kept();
        let places: Vec<Place> = kept.into_iter().map(|slot| slot.place).collect();
        let still = Place::Still(8, (1, 2));
        assert_eq!(places, [Place::Poster(7), Place::Poster(8), still]);
    }

    #[test]
    fn what_is_past_the_most_is_only_counted() {
        let still = json!({"season": 1, "episode": 1, "image": "a"});
        let many = json!({"episode_stills": vec![still; MOST + 3]});
        let mut slots = Slots::default();
        slots.add_entry(1, (Kind::Series, &row(&many)));
        assert_eq!(slots.count(), MOST + 3);
        let (kept, too_many) = slots.kept();
        assert_eq!((kept.len(), too_many), (MOST, 3));
    }
}
