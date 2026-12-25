/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.135239
+ Revised: 	2026/12/25 19:45:12.766382
*/

//! What an import did, as the app shows it.

use serde::Serialize;

/// How many of each were added, changed or left out.
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub library_entries: usize,
    pub library_updated: usize,
    pub library_skipped: usize,
    pub episodes: usize,
    pub lists: usize,
    pub list_items: usize,
    pub lists_skipped: usize,
    pub list_items_skipped: usize,
    pub reviews: usize,
    pub reviews_skipped: usize,
    pub comments: usize,
    pub comments_skipped: usize,
    pub follows: usize,
    pub follows_skipped: usize,
    pub blocks: usize,
    pub pictures: usize,
    pub pictures_skipped: usize,
}

impl Summary {
    /// Writes the most telling numbers to the log.
    pub fn log(&self, user: i32) {
        let (entries, episodes) = (self.library_entries, self.episodes);
        let (comments, follows) = (self.comments, self.follows);
        tracing::info!(
            "Renar-export import finished for user_id={user}: {entries} library entries, \
             {episodes} episodes, {comments} comments, {follows} follows"
        );
    }
}
