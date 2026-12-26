/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.656468
+ Revised: 	2026/12/26 01:26:06.763060
*/

//! The comments of an export. Each of its tables numbers its own, so an id only means something
//! together with the table it is from.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use renar_model_titles::fields::cut;
use renar_model_titles::title_key;

use super::super::tables::{Cells, Table, Tables};
use super::{episode, moment, number};
use crate::refusal::Refusal;
use crate::values::{LONGEST_COMMENT, plain};

const ON_SERIES: Table = Table {
    name: "show_comment.csv",
    columns: &[
        "id",
        "parent_comment_id",
        "comment",
        "created_at",
        "tv_show_id",
    ],
    is_keyed: false,
};
const ON_EPISODES: Table = Table {
    name: "episode_comment.csv",
    columns: &[
        "id",
        "parent_comment_id",
        "comment",
        "created_at",
        "tv_show_name",
        "episode_season_number",
        "episode_number",
    ],
    is_keyed: false,
};
const ON_FILMS: Table = Table {
    name: "comments-prod-comments.csv",
    columns: &[
        "uuid",
        "parent_uuid",
        "text",
        "created_at",
        "movie_name",
        "type",
    ],
    is_keyed: false,
};

/// What a comment is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum On {
    /// A series, or an episode of it.
    Series(i32, Option<(i32, i32)>),
    /// A film, by the key of its name.
    Film(String),
    /// Nothing the export says enough of.
    Unknown,
}

/// A comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Its id, if it has one.
    pub id: Option<String>,
    /// That of the one it answers.
    pub parent: Option<String>,
    pub on: On,
    pub text: String,
    /// When it was written. None when the export doesn't say, or says a moment still to come: the
    /// comment would stay above everybody's until then.
    pub at: Option<DateTime<Utc>>,
}

/// Reads a comment, all of which have their first four columns alike.
fn comment(cells: &Cells<'_>, (table, on): (&str, On)) -> Comment {
    let id = |column| {
        let id = cells.get(column).filter(|id| !id.is_empty())?;
        Some(format!("{table}:{id}"))
    };
    Comment {
        id: id(0),
        parent: id(1),
        on,
        text: cut(&plain(&cells.text(2)), LONGEST_COMMENT),
        at: moment(cells.get(3).as_deref()).filter(|at| *at <= Utc::now()),
    }
}

/// Reads the comments.
pub fn read(
    tables: &mut Tables<'_>,
    by_name: &HashMap<String, Option<i32>>,
) -> Result<Vec<Comment>, Refusal> {
    let mut comments = Vec::new();
    tables.each(&ON_SERIES, |cells| {
        let on = number(cells, 4).map_or(On::Unknown, |id| On::Series(id, None));
        comments.push(comment(cells, ("show", on)));
    })?;
    tables.each(&ON_EPISODES, |cells| {
        let series = by_name.get(&cells.text(4)).copied().flatten();
        let on = series.zip(episode(cells, (5, 6)));
        let on = on.map_or(On::Unknown, |(id, episode)| On::Series(id, Some(episode)));
        comments.push(comment(cells, ("episode", on)));
    })?;
    tables.each(&ON_FILMS, |cells| {
        // Likes and reports are in there too.
        if cells.is(5, "comment") || cells.is(5, "reply") {
            let on = On::Film(title_key(&cells.text(4)));
            comments.push(comment(cells, ("movie", on)));
        }
    })?;
    Ok(comments)
}
