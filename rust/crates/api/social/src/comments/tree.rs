/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.738556
+ Revised: 	2026/12/25 17:08:54.282856
*/

//! A thread as it is answered: each comment with the replies beneath it.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use renar_api_shared::moment;
use renar_platform_database::Perks;
use renar_platform_database::social::{Author, CommentRow, Facts, Reactions};
use serde::Serialize;

use super::DEEPEST;
use crate::looks::{Look, look};

/// A comment in an answer. A placeholder, left by a deleted account under which others replied,
/// has no number of its writer, no name and an empty text.
#[derive(Serialize)]
pub struct CommentOut {
    id: i32,
    user_id: Option<i32>,
    parent_id: Option<i32>,
    #[serde(flatten)]
    look: Look,
    text: String,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    #[serde(flatten)]
    reactions: Reactions,
    mine: bool,
    reported_by_me: bool,
    seen_by_author: bool,
    author_rating: Option<i32>,
    replies: Vec<CommentOut>,
}

/// What a thread is made of.
pub struct Thread<'a> {
    /// The reader.
    pub reader: i32,
    /// The comments by their number.
    pub rows: &'a HashMap<i32, CommentRow>,
    /// The replies of each, oldest first, those of hidden accounts left out.
    pub replies: HashMap<i32, Vec<i32>>,
    /// Who wrote them.
    pub writers: HashMap<i32, Author>,
    /// What the writers' libraries say of the thread's title.
    pub facts: HashMap<i32, Facts>,
    /// The site's perks.
    pub perks: Perks,
}

impl Thread<'_> {
    /// A comment with what hangs from it; none when it is gone.
    pub fn told(&self, id: i32, depth: usize) -> Option<CommentOut> {
        let row = self.rows.get(&id)?;
        let writer = row.user_id.and_then(|user| self.writers.get(&user));
        let facts = row.user_id.and_then(|user| self.facts.get(&user));
        let facts = facts.copied().unwrap_or_default();
        let beneath = self.replies.get(&id).filter(|_| depth < DEEPEST);
        let replies = beneath
            .into_iter()
            .flatten()
            .filter_map(|reply| self.told(*reply, depth + 1));
        Some(CommentOut {
            id,
            user_id: row.user_id,
            parent_id: row.parent_id,
            look: look(writer, self.perks),
            text: row.text.clone(),
            created_at: row.created_at,
            reactions: row.reactions,
            mine: row.user_id == Some(self.reader),
            reported_by_me: row.reported_by_me,
            seen_by_author: facts.seen,
            author_rating: facts.rating,
            replies: replies.collect(),
        })
    }
}
