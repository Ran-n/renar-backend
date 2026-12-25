/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.566770
+ Revised: 	2026/12/25 19:45:11.988092
*/

//! What someone wrote for others, and whom they follow and block.

use std::path::Path;

use chrono::{DateTime, Utc};
use renar_api_shared::ApiError;
use renar_platform_database::Work;
use renar_platform_database::transfers::{ExportedComment, ExportedReview};
use serde::Serialize;

use super::account::TitleOut;
use super::write::{List, iso};

/// A comment. Its numbers are this server's own, there so that an import can tell which of these
/// comments an answer belongs beneath.
#[derive(Serialize)]
struct CommentOut {
    id: i32,
    parent_id: Option<i32>,
    text: String,
    #[serde(flatten)]
    title: TitleOut,
    season: Option<i32>,
    episode: Option<i32>,
    is_reply: bool,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
}

impl From<ExportedComment> for CommentOut {
    fn from(comment: ExportedComment) -> Self {
        Self {
            id: comment.id,
            parent_id: comment.parent_id,
            text: comment.text,
            title: comment.title.into(),
            season: comment.season,
            episode: comment.episode,
            is_reply: comment.parent_id.is_some(),
            created_at: comment.created_at,
        }
    }
}

/// Writes the comments.
pub async fn write_comments(work: &mut Work, user: i32, to: &Path) -> Result<(), ApiError> {
    let mut list = List::new(to)?;
    for comment in work.exported_comments(user).await? {
        list.add(&[CommentOut::from(comment)])?;
    }
    list.end()
}

#[derive(Serialize)]
struct ReviewOut {
    #[serde(flatten)]
    title: TitleOut,
    text: String,
    rating: i32,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "iso")]
    updated_at: DateTime<Utc>,
}

impl From<ExportedReview> for ReviewOut {
    fn from(review: ExportedReview) -> Self {
        Self {
            title: review.title.into(),
            text: review.text,
            rating: review.rating,
            created_at: review.created_at,
            updated_at: review.updated_at,
        }
    }
}

/// Writes the reviews.
pub async fn write_reviews(work: &mut Work, user: i32, to: &Path) -> Result<(), ApiError> {
    let mut list = List::new(to)?;
    for review in work.exported_reviews(user).await? {
        list.add(&[ReviewOut::from(review)])?;
    }
    list.end()
}

#[derive(Serialize)]
struct BlockedOut {
    username: String,
    #[serde(serialize_with = "iso")]
    blocked_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct SocialOut {
    following: Vec<String>,
    followers: Vec<String>,
    blocked_users: Vec<BlockedOut>,
}

/// Whom the account follows and blocks, and who follows it. Who blocks it isn't its to know.
pub async fn social(work: &mut Work, user: i32) -> Result<SocialOut, ApiError> {
    let blocked = work.names_blocked_by(user).await?.into_iter();
    let blocked = blocked.map(|(username, blocked_at)| BlockedOut {
        username,
        blocked_at,
    });
    Ok(SocialOut {
        following: work.names_followed_by(user).await?,
        followers: work.names_following(user).await?,
        blocked_users: blocked.collect(),
    })
}
