/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:31.936721
+ Revised: 	2026/12/28 04:41:27.821613
*/

//! The statements of this area: who may see whom, following and blocking, profiles, reviews,
//! comments, reactions, reports, notifications and the feed.

/// The condition that the account in `$column` is shown to the reader bound as `$1`: no block
/// stands between them, whoever made it, and it isn't suspended. A null column, the author of a
/// placeholder, is shown.
macro_rules! shown_to_reader {
    ($column:literal) => {
        concat!(
            "NOT EXISTS (SELECT FROM user_blocks AS wall
                WHERE (wall.blocker_id = $1 AND wall.blocked_id = ",
            $column,
            ") OR (wall.blocked_id = $1 AND wall.blocker_id = ",
            $column,
            "))
            AND NOT EXISTS (SELECT FROM users AS suspended
                WHERE suspended.banned AND suspended.id = ",
            $column,
            ")"
        )
    };
}

/// The columns that count the reactions to the row `$target` for the reader bound as `$1`. A
/// suspended account's reaction isn't counted.
macro_rules! reaction_columns {
    ($table:literal, $key:literal, $target:literal) => {
        concat!(
            "(SELECT count(*) FROM ",
            $table,
            " AS r JOIN users AS u ON u.id = r.user_id
                WHERE r.",
            $key,
            " = ",
            $target,
            " AND r.value > 0 AND NOT u.banned) AS likes,
            (SELECT count(*) FROM ",
            $table,
            " AS r JOIN users AS u ON u.id = r.user_id
                WHERE r.",
            $key,
            " = ",
            $target,
            " AND r.value < 0 AND NOT u.banned) AS dislikes,
            EXISTS (SELECT FROM ",
            $table,
            " AS r JOIN users AS u ON u.id = r.user_id
                WHERE r.",
            $key,
            " = ",
            $target,
            " AND r.user_id = $1 AND r.value > 0 AND NOT u.banned) AS liked_by_me,
            EXISTS (SELECT FROM ",
            $table,
            " AS r JOIN users AS u ON u.id = r.user_id
                WHERE r.",
            $key,
            " = ",
            $target,
            " AND r.user_id = $1 AND r.value < 0 AND NOT u.banned) AS disliked_by_me"
        )
    };
}

pub(crate) mod comment_writes;
mod comments;
mod follows;
mod notifications;
mod people;
mod reactions;
mod reports;
mod reviews;
mod timelines;

use serde::Serialize;
use sqlx::FromRow;

pub use comment_writes::{NewComment, ThreadRoot};
pub use comments::{CommentRow, Facts, Order, ParentRow, ThreadKey};
pub use follows::Side;
pub use notifications::{Listed, NotificationRow};
pub use people::{Author, Profile, Standing};
pub use reactions::Reactable;
pub use reports::Reported;
pub use reviews::{ReviewRow, ReviewText};
pub use timelines::FeedRow;

/// The part of a long list a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    /// How many at most.
    pub limit: i64,
    /// How many come before.
    pub offset: i64,
}

/// How the reader and others reacted to something, as answers have it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRow, Serialize)]
pub struct Reactions {
    /// How many like it.
    pub likes: i64,
    /// How many don't.
    pub dislikes: i64,
    /// Whether the reader likes it.
    pub liked_by_me: bool,
    /// Whether the reader doesn't.
    pub disliked_by_me: bool,
}
