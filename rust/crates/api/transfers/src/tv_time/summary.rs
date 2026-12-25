/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.037368
+ Revised: 	2026/12/25 19:45:13.532727
*/

//! What an import did, as the app shows it.

use serde::Serialize;

/// How many of the titles that no catalogue knows are told.
pub const MOST_TOLD: usize = 20;

/// How many of each were added, changed or left out.
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub shows: usize,
    pub updated: usize,
    pub episodes: usize,
    pub movies: usize,
    pub lists: usize,
    pub lists_updated: usize,
    pub list_items: usize,
    pub list_items_skipped: usize,
    pub comments: usize,
    pub comments_skipped: usize,
    pub rewatches: usize,
    pub rewatches_skipped: usize,
    pub skipped: usize,
    pub errors: usize,
    /// The names of what no catalogue knows.
    pub unmatched: Vec<String>,
}

impl Summary {
    /// Writes the most telling numbers to the log.
    pub fn log(&self, user: i32) {
        let Self {
            shows,
            episodes,
            movies,
            lists,
            comments,
            ..
        } = self;
        let (skipped, errors) = (self.skipped, self.errors);
        tracing::info!(
            "TV Time import finished for user_id={user}: {shows} shows, {episodes} episodes, \
             {movies} movies, {lists} lists, {comments} comments, {skipped} skipped, {errors} \
             errors"
        );
    }
}
