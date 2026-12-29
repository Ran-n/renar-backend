/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.041492
+ Revised: 	2026/12/29 18:33:56.543820
*/

//! What an answer about entries needs beside them, asked for all of them at once.

use std::collections::HashMap;

use chrono::NaiveDate;
use renar_model_library::{Episode, EpisodeCounts};

use super::out::is_out;
use super::{Entry, Eyes, Moment, Position};
use crate::titles::StoredEdition;
use crate::{Result, Work};

/// An entry and what belongs to its title.
#[derive(Debug, Clone)]
pub struct EntrySheet {
    /// It.
    pub entry: Entry,
    /// The genres, by name.
    pub genres: Vec<String>,
    /// The authors of a book, in their order: their number and name.
    pub authors: Vec<(i32, String)>,
    /// Where its owner is in a series.
    pub position: Position,
    /// How many of them were shown and how many its owner has left.
    pub counts: EpisodeCounts,
    /// Its owner's edition of a book.
    pub edition: Option<StoredEdition>,
}

/// An episode's title, season, number, name and day.
type EpisodeRow = (i32, i32, i32, Option<String>, Option<NaiveDate>);

/// Rows by the title they belong to, in the order they came.
fn by_title<T>(rows: impl IntoIterator<Item = (i32, T)>) -> HashMap<i32, Vec<T>> {
    let mut lists: HashMap<i32, Vec<T>> = HashMap::new();
    for (title, row) in rows {
        lists.entry(title).or_default().push(row);
    }
    lists
}

impl Work {
    async fn genres_of(&mut self, titles: &[i32]) -> Result<HashMap<i32, Vec<String>>> {
        let list = "SELECT title_id, name FROM genres JOIN title_genres ON genre_id = id
            WHERE title_id = ANY($1) ORDER BY name";
        let list = sqlx::query_as(list).bind(titles);
        let rows: Vec<(i32, String)> = list.fetch_all(&mut *self.0).await?;
        Ok(by_title(rows))
    }

    async fn authors_of(&mut self, titles: &[i32]) -> Result<HashMap<i32, Vec<(i32, String)>>> {
        let list = "SELECT title_id, id, name FROM authors JOIN title_authors ON author_id = id
            WHERE title_id = ANY($1) ORDER BY position";
        let list = sqlx::query_as(list).bind(titles);
        let rows: Vec<(i32, i32, String)> = list.fetch_all(&mut *self.0).await?;
        let rows = rows
            .into_iter()
            .map(|(title, id, name)| (title, (id, name)));
        Ok(by_title(rows))
    }

    /// The episodes of these titles, by season and number.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn episodes_of(&mut self, titles: &[i32]) -> Result<HashMap<i32, Vec<Episode>>> {
        let list = "SELECT title_id, season, episode_number, name, air_date FROM episodes
            WHERE title_id = ANY($1) ORDER BY season, episode_number";
        let list = sqlx::query_as(list).bind(titles);
        let rows: Vec<EpisodeRow> = list.fetch_all(&mut *self.0).await?;
        let episode = |(title, season, number, name, air_date)| {
            let episode = Episode {
                season,
                number,
                name,
                air_date,
            };
            (title, episode)
        };
        Ok(by_title(rows.into_iter().map(episode)))
    }

    /// The same entries, each with what an answer says of it, in the same order. For others they are as if
    /// nobody had heard of what leaked. `today` is the day it is for whoever asks.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn sheets(
        &mut self,
        mut entries: Vec<Entry>,
        (eyes, today): (Eyes, NaiveDate),
    ) -> Result<Vec<EntrySheet>> {
        if eyes == Eyes::Others {
            self.hide_early(&mut entries).await?;
        }
        let titles: Vec<i32> = entries.iter().map(|entry| entry.title.id).collect();
        let editions: Vec<i32> = entries.iter().filter_map(|one| one.edition_id).collect();
        let genres = self.genres_of(&titles).await?;
        let authors = self.authors_of(&titles).await?;
        let mut positions = self.positions((&entries, eyes), today).await?;
        let editions = self.editions(&editions).await?;
        let ids: Vec<i32> = entries.iter().map(|entry| entry.id).collect();
        let counts = self.episode_counts((&ids, eyes)).await?;
        // Several of these entries may be of one title, when they are of several people.
        let sheet = |entry: Entry| {
            let title = entry.title.id;
            EntrySheet {
                genres: genres.get(&title).cloned().unwrap_or_default(),
                authors: authors.get(&title).cloned().unwrap_or_default(),
                position: positions.remove(&entry.id).unwrap_or_default(),
                counts: counts.get(&entry.id).copied().unwrap_or_default(),
                edition: editions
                    .iter()
                    .find(|edition| Some(edition.id) == entry.edition_id)
                    .cloned(),
                entry,
            }
        };
        Ok(entries.into_iter().map(sheet).collect())
    }

    /// The episodes of an entry's series that were out for its owner at a moment, the specials too: season
    /// and number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn shown_list(&mut self, entry: &Entry, moment: &Moment) -> Result<Vec<(i32, i32)>> {
        let list = concat!(
            "SELECT season, episode_number FROM episodes WHERE title_id = $1 AND ",
            is_out!("episodes", "$2", "$3", "$4"),
            " ORDER BY season, episode_number"
        );
        let list = sqlx::query_as(list).bind(entry.title.id);
        let list = list.bind(moment.day()).bind(entry.user_id).bind(moment.at);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
