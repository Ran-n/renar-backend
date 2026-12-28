/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.621436
+ Revised: 	2026/12/28 15:01:07.107578
*/

//! What an import uses of an export of TV Time's, read out of its tables:
//!
//! - `user_tv_show_data.csv`: every series, with its number at `TheTVDB`, and whether it is a
//!   favourite;
//! - `followed_tv_show.csv`: which of them were archived;
//! - `user_show_special_status.csv`: those kept for later;
//! - `tv_show_rate.csv`: their grades;
//! - `tracking-prod-records-v2.csv`: the episodes watched;
//! - `tracking-prod-records.csv`: the films;
//! - `lists-prod-lists.csv`: the lists;
//! - `show_comment.csv`, `episode_comment.csv` and `comments-prod-comments.csv`: the comments its
//!   owner wrote, nobody else's;
//! - `rewatched_episode.csv`: how often an episode was watched again.

mod comments;
mod films;
mod lists;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, NaiveDateTime, Utc};
use renar_model_auth::strip;
use renar_model_library::is_ahead;
use renar_outside_tvdb::series_id;

use super::tables::{Cells, Table, Tables};
use crate::archives::patience::Patience;
use crate::archives::zipped::Zipped;
use crate::limits::{MOST_COMMENTS, MOST_EPISODE_REWATCHES, MOST_TITLES};
use crate::refusal::Refusal;
use crate::values::{episode_cell, number_cell, season_cell, title_cell};

pub use comments::{Comment, On};
pub use films::{Film, Films};
pub use lists::{Item, List};

/// The one table every export has, by which one is told from any other archive.
pub const SERIES_TABLE: &str = "user_tv_show_data.csv";

const SERIES: Table = Table {
    name: SERIES_TABLE,
    columns: &["tv_show_id", "tv_show_name", "is_favorited"],
    is_keyed: true,
};
const FOLLOWED: Table = Table {
    name: "followed_tv_show.csv",
    columns: &["tv_show_id", "archived"],
    is_keyed: true,
};
const SPECIAL: Table = Table {
    name: "user_show_special_status.csv",
    columns: &["tv_show_id", "status"],
    is_keyed: true,
};
const GRADES: Table = Table {
    name: "tv_show_rate.csv",
    columns: &["tv_show_id", "rating"],
    is_keyed: true,
};
const EPISODES: Table = Table {
    name: "tracking-prod-records-v2.csv",
    columns: &["s_id", "s_no", "ep_no", "created_at"],
    is_keyed: false,
};
const REWATCHES: Table = Table {
    name: "rewatched_episode.csv",
    columns: &[
        "tv_show_name",
        "episode_season_number",
        "episode_number",
        "cpt",
        "updated_at",
        "created_at",
    ],
    is_keyed: false,
};

/// A series of an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// Its number at `TheTVDB`.
    pub id: i32,
    pub name: String,
    pub is_favorite: bool,
}

/// How its owner stood with a series.
#[derive(Debug, Default)]
pub struct Marks {
    pub archived: HashMap<i32, bool>,
    pub for_later: HashSet<i32>,
    pub grades: HashMap<i32, Option<i32>>,
}

/// An episode that was watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub series: Option<i32>,
    pub episode: Option<(i32, i32)>,
    pub at: Option<DateTime<Utc>>,
}

/// An episode that was watched again, so many times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rewatched {
    pub series: Option<i32>,
    pub episode: Option<(i32, i32)>,
    pub times: usize,
    pub at: Option<DateTime<Utc>>,
}

/// An export.
#[derive(Debug, Default)]
pub struct Export {
    /// None for a row that names no series.
    pub series: Vec<Option<Series>>,
    pub marks: Marks,
    pub episodes: Vec<Seen>,
    pub films: Films,
    /// None for a row that is no list.
    pub lists: Vec<Option<List>>,
    pub comments: Vec<Comment>,
    pub rewatches: Vec<Rewatched>,
    /// The numbers of the series by their names as the export has them, letter for letter: some
    /// of its tables have nothing else.
    by_name: HashMap<String, Option<i32>>,
}

/// A date in an export, which is in UTC. None for one still to come, since nothing in one is, nor for one before
/// anybody watched anything: TV Time writes a date that it doesn't have as one of the year 1.
fn moment(cell: Option<&str>) -> Option<DateTime<Utc>> {
    let text = strip(cell?);
    let read = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S");
    if read.is_err() && !text.is_empty() {
        tracing::info!("a date of an import can't be read: its own time is used");
    }
    let years = 1900..=9999;
    let read = read.ok().filter(|moment| years.contains(&moment.year()));
    let read = read.map(|moment| moment.and_utc());
    read.filter(|moment| !is_ahead(*moment, Utc::now()))
}

fn number(cells: &Cells<'_>, column: usize) -> Option<i32> {
    cells.get(column).as_deref().and_then(series_id)
}

fn episode(cells: &Cells<'_>, (season, number): (usize, usize)) -> Option<(i32, i32)> {
    let season = season_cell(cells.get(season).as_deref())?;
    Some((season, episode_cell(cells.get(number).as_deref())?))
}

/// Up to five stars, or a grade up to ten, out of a hundred. Nothing is how TV Time writes that
/// there is no grade.
fn grade(cell: Option<&str>) -> Option<i32> {
    let given = number_cell(cell).filter(|given| *given > 0)?;
    let step = if given <= 5 { 20 } else { 10 };
    i32::try_from(given.saturating_mul(step).min(100)).ok()
}

impl Export {
    /// Reads one, a table after the other through `place`.
    ///
    /// # Errors
    ///
    /// When it is damaged or too large.
    pub fn read(path: &Path, place: PathBuf, patience: &Patience) -> Result<Self, Refusal> {
        let archive = Zipped::open(path, patience)?.ok_or(Refusal::Damaged)?;
        let mut tables = Tables::of(archive, place, patience)?;
        let mut export = Self::default();
        export.read_series(&mut tables)?;
        export.read_marks(&mut tables)?;
        tables.each(&EPISODES, |cells| {
            export.episodes.push(Seen {
                series: number(cells, 0),
                episode: episode(cells, (1, 2)),
                at: moment(cells.get(3).as_deref()),
            });
        })?;
        export.films = Films::read(&mut tables)?;
        export.lists = lists::read(&mut tables, &export.films)?;
        export.comments = comments::read(&mut tables, &export.by_name)?;
        export.read_rewatches(&mut tables)?;
        Ok(export)
    }

    /// Refuses more than anyone has, before anything is written.
    ///
    /// # Errors
    ///
    /// When there is.
    pub fn check_counts(&self) -> Result<(), Refusal> {
        let listed = self.lists.iter().flatten().map(|list| list.items.len());
        let titles = self.series.len() + self.films.every.len();
        if titles > MOST_TITLES || listed.sum::<usize>() > MOST_TITLES {
            return Err(Refusal::TooManyTitles);
        }
        if self.comments.len() > MOST_COMMENTS {
            return Err(Refusal::TooManyComments);
        }
        Ok(())
    }

    fn read_series(&mut self, tables: &mut Tables<'_>) -> Result<(), Refusal> {
        tables.each(&SERIES, |cells| {
            let (id, called) = (number(cells, 0), cells.text(1));
            let name = title_cell(Some(&called));
            let is_favorite = cells.is(2, "1");
            let series = id.filter(|_| !name.is_empty()).map(|id| Series {
                id,
                name,
                is_favorite,
            });
            self.series.push(series);
            if !called.is_empty() {
                self.by_name.insert(called, id);
            }
        })
    }

    fn read_marks(&mut self, tables: &mut Tables<'_>) -> Result<(), Refusal> {
        let marks = &mut self.marks;
        tables.each(&FOLLOWED, |cells| {
            let is_archived = cells.is(1, "1");
            marks
                .archived
                .extend(number(cells, 0).map(|id| (id, is_archived)));
        })?;
        tables.each(&SPECIAL, |cells| {
            let id = number(cells, 0).filter(|_| cells.is(1, "for_later"));
            marks.for_later.extend(id);
        })?;
        tables.each(&GRADES, |cells| {
            let grade = grade(cells.get(1).as_deref());
            marks.grades.extend(number(cells, 0).map(|id| (id, grade)));
        })
    }

    fn read_rewatches(&mut self, tables: &mut Tables<'_>) -> Result<(), Refusal> {
        let (by_name, rewatches) = (&self.by_name, &mut self.rewatches);
        tables.each(&REWATCHES, |cells| {
            let times = number_cell(cells.get(3).as_deref()).unwrap_or_default();
            let times = times.clamp(0, MOST_EPISODE_REWATCHES);
            let changed = moment(cells.get(4).as_deref());
            rewatches.push(Rewatched {
                series: by_name.get(&cells.text(0)).copied().flatten(),
                episode: episode(cells, (1, 2)),
                times: usize::try_from(times).unwrap_or_default(),
                at: changed.or_else(|| moment(cells.get(5).as_deref())),
            });
        })
    }
}
