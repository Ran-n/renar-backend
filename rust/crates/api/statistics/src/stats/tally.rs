/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.226758
+ Revised: 	2026/12/25 17:24:59.638560
*/

//! What the entries alone say: minutes, counts, ratings and genres.

use std::collections::{BTreeMap, HashMap};

use renar_model_titles::title_url;
use renar_platform_database::statistics::Counted;
use serde::{Serialize, Serializer};

use crate::counts::Counts;

/// Minutes of a film or an episode whose length nobody knows. The database's triggers, which keep
/// `users.total_watch_minutes`, use the same.
const DEFAULT_FILM_RUNTIME: i32 = 110;
pub const DEFAULT_EPISODE_RUNTIME: i32 = 40;
const SHOWS_NAMED: usize = 20;
const GENRES_NAMED: usize = 20;

/// Whether the pictures an owner put in place of the catalogue's show: while they are premium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnPictures {
    Shown,
    Hidden,
}

/// What is read beside the entries, by entry.
#[derive(Debug, Default)]
pub struct Extras {
    /// The minutes each show's own episode lengths add.
    pub corrections: HashMap<i32, i64>,
    /// The times each book was read again.
    pub rereads: HashMap<i32, i64>,
}

/// A genre and how many entries have it.
#[derive(Serialize)]
struct Genre {
    genre: String,
    count: i64,
}

/// One of the shows watched the most.
#[derive(Serialize)]
pub struct MostWatched {
    title: String,
    episodes: i64,
    minutes: i64,
    poster_url: Option<String>,
}

/// See the module. A book adds no watch time: it counts as read, once per finish, as being read,
/// and by its pages.
#[derive(Serialize, Default)]
pub struct LibraryTally {
    total_watch_minutes: i64,
    film_minutes: i64,
    tv_minutes: i64,
    films_watched: i64,
    episodes_watched: i64,
    shows_completed: i64,
    shows_watching: i64,
    favorites: i64,
    books_read: i64,
    books_reading: i64,
    pages_read: i64,
    avg_rating: Option<i64>,
    rating_distribution: BTreeMap<String, i64>,
    by_status: Counts<String>,
    by_type: Counts<String>,
    #[serde(serialize_with = "genres")]
    top_genres: Counts<String>,
    /// Episodes of each show, in the order of the entries.
    #[serde(skip)]
    per_show: Counts<i32>,
    #[serde(skip)]
    ratings: Vec<i64>,
}

fn genres<S: Serializer>(counts: &Counts<String>, to: S) -> Result<S::Ok, S::Error> {
    let most = counts.most_common(GENRES_NAMED).into_iter();
    let named = most.map(|(genre, count)| Genre { genre, count });
    named.collect::<Vec<_>>().serialize(to)
}

/// The label of the ten a rating falls in, such as `61-70`.
fn decile(rating: i64) -> String {
    let start = (rating - 1) / 10 * 10 + 1;
    format!("{start}-{}", (start + 9).min(100))
}

/// The average, halves to the even neighbour.
fn average(ratings: &[i64]) -> Option<i64> {
    let (sum, count) = (
        ratings.iter().sum::<i64>(),
        i64::try_from(ratings.len()).ok()?,
    );
    let (whole, rest) = (sum.checked_div(count)?, sum % count);
    let rounds_up = 2 * rest > count || (2 * rest == count && whole % 2 == 1);
    Some(whole + i64::from(rounds_up))
}

/// Only an unknown length takes the usual one: none at all is a length.
fn runtime(entry: &Counted, usual: i32) -> i64 {
    i64::from(entry.runtime_minutes.unwrap_or(usual))
}

impl LibraryTally {
    /// Tallies the entries, in their order.
    pub fn of(entries: &[Counted], extras: &Extras) -> Self {
        let mut tally = Self::default();
        for entry in entries {
            tally.add(entry, extras);
        }
        tally.total_watch_minutes = tally.film_minutes + tally.tv_minutes;
        tally.avg_rating = average(&tally.ratings);
        for rating in &tally.ratings {
            *tally
                .rating_distribution
                .entry(decile(*rating))
                .or_default() += 1;
        }
        tally
    }

    fn add(&mut self, entry: &Counted, extras: &Extras) {
        self.favorites += i64::from(entry.is_favorite);
        let rating = entry.rating.filter(|rating| *rating != 0);
        self.ratings.extend(rating.map(i64::from));
        for genre in &entry.genres {
            self.top_genres.add(genre, 1);
        }
        self.by_status.add(&entry.status, 1);
        self.by_type.add(&entry.kind, 1);
        match entry.kind.as_str() {
            "film" => self.add_film(entry),
            "tv_show" => self.add_show(entry, &extras.corrections),
            _ => self.add_book(entry, &extras.rereads),
        }
    }

    fn add_film(&mut self, entry: &Counted) {
        if entry.status == "completed" {
            self.films_watched += 1;
            self.film_minutes += runtime(entry, DEFAULT_FILM_RUNTIME);
        }
    }

    fn add_show(&mut self, entry: &Counted, corrections: &HashMap<i32, i64>) {
        let is_completed = entry.status == "completed";
        self.shows_completed += i64::from(is_completed);
        self.shows_watching += i64::from(entry.status == "watching");
        let mut seen = i64::from(entry.episodes_watched);
        // A completed show without any episode marked counts in full.
        if is_completed && seen == 0 {
            seen = i64::from(entry.total_episodes.unwrap_or_default());
        }
        self.episodes_watched += seen;
        self.per_show.add(&entry.id, seen);
        let correction = corrections.get(&entry.id).copied().unwrap_or_default();
        self.tv_minutes += seen * runtime(entry, DEFAULT_EPISODE_RUNTIME) + correction;
    }

    fn add_book(&mut self, entry: &Counted, rereads: &HashMap<i32, i64>) {
        let again = rereads.get(&entry.id).copied().unwrap_or_default();
        if entry.status == "completed" {
            self.books_read += 1 + again;
        } else if entry.status == "watching" {
            self.books_reading += 1;
        }
        let whole = i64::from(entry.pages_total.unwrap_or_default());
        self.pages_read += i64::from(entry.pages_read) + again * whole;
    }

    /// The shows with the most episodes seen, without those with none.
    pub fn most_watched(
        &self,
        (entries, extras): (&[Counted], &Extras),
        own: OwnPictures,
    ) -> Vec<MostWatched> {
        let by_id: HashMap<i32, &Counted> = entries.iter().map(|entry| (entry.id, entry)).collect();
        let row = |(id, episodes): (i32, i64)| {
            let entry = by_id.get(&id)?;
            let correction = extras.corrections.get(&id).copied().unwrap_or_default();
            Some(MostWatched {
                title: entry.title.clone(),
                episodes,
                minutes: episodes * runtime(entry, DEFAULT_EPISODE_RUNTIME) + correction,
                poster_url: poster(entry, own),
            })
        };
        let most = self.per_show.most_common(SHOWS_NAMED).into_iter();
        let seen = most.filter(|(_, episodes)| *episodes != 0);
        seen.filter_map(row).collect()
    }
}

/// The owner's own picture while they are premium, else the title's.
fn poster(entry: &Counted, shown: OwnPictures) -> Option<String> {
    let own = entry
        .own_poster
        .as_ref()
        .filter(|_| shown == OwnPictures::Shown);
    let shared = || {
        entry
            .has_poster
            .then(|| title_url(entry.title_id, "poster"))
    };
    own.map(|hash| format!("/images/{hash}")).or_else(shared)
}
