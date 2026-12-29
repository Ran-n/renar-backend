/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:34.183862
+ Revised: 	2026/12/29 19:45:26.825468
*/

//! Entries of other people's libraries: one account's, and those of everyone someone follows.

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;
use sqlx::FromRow;

use super::Slice;
use crate::library::{Entry, Eyes, newest_for_others, select_entries};
use crate::{Result, Work};

/// What the feed tells of an entry of someone followed.
#[derive(Debug, Clone, FromRow)]
pub struct FeedRow {
    /// Its number.
    pub id: i32,
    /// Whose it is.
    pub user_id: i32,
    /// The number of its title.
    pub title_id: i32,
    /// What the title is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// Whether the title has a poster.
    pub has_poster: bool,
    /// The hash of the picture its owner put in the poster's place.
    pub own_poster: Option<String>,
    /// Where they are with it by the official dates, by its name.
    pub status: String,
    /// Their grade.
    pub rating: Option<i32>,
    /// How many episodes they saw, of those that aired.
    pub episodes_watched: i32,
    /// The episodes of the series.
    pub total_episodes: Option<i32>,
    /// How many pages they read.
    pub pages_read: i32,
    /// The pages of their copy.
    pub pages_total: Option<i32>,
    /// When it was last changed.
    pub updated_at: DateTime<Utc>,
}

/// The page is made of the newest entries of each account alone, `$4` at most, which an index has
/// in order: the size of the libraries doesn't count.
const FEED: &str = concat!(
    "SELECT media_items.id, media_items.user_id, titles.id AS title_id,
        titles.media_type::text AS kind, titles.title, titles.year,
        coalesce(titles.poster_url, '') <> '' AS has_poster, images.hash AS own_poster,
        media_items.status::text AS status, rating, episodes_watched, titles.total_episodes,
        pages_read, coalesce(edition_pages, nullif(editions.page_count, 0), titles.page_count)
            AS pages_total, page.changed_at AS updated_at
    FROM (SELECT newest.id, newest.changed_at FROM follows CROSS JOIN LATERAL ",
    newest_for_others!("followed_id", "$4"),
    " AS newest WHERE follower_id = $1 AND ",
    shown_to_reader!("follows.followed_id"),
    " ORDER BY newest.changed_at DESC, newest.id DESC LIMIT $2 OFFSET $3) AS page
        JOIN media_items ON media_items.id = page.id
        JOIN titles ON titles.id = media_items.title_id
        LEFT JOIN editions ON editions.id = media_items.edition_id
        LEFT JOIN images ON images.id = custom_poster_image_id
    ORDER BY page.changed_at DESC, media_items.id DESC"
);

/// The same page for others.
const LIBRARY_FOR_OTHERS: &str = concat!(
    "WITH page AS MATERIALIZED (SELECT id, changed_at FROM ",
    newest_for_others!("$1", "($2::bigint + $3::bigint)"),
    " AS newest ORDER BY changed_at DESC, id DESC LIMIT $2 OFFSET $3) ",
    select_entries!(),
    "JOIN page ON page.id = media_items.id ORDER BY page.changed_at DESC, page.id DESC"
);

impl Work {
    /// One page of an account's library, the last changed first. Who may see it is the caller's
    /// to check.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn library_of(
        &mut self,
        (user, eyes): (i32, Eyes),
        slice: Slice,
    ) -> Result<Vec<Entry>> {
        let own = concat!(
            select_entries!(),
            "WHERE media_items.user_id = $1
            ORDER BY media_items.updated_at DESC, media_items.id DESC LIMIT $2 OFFSET $3"
        );
        let list = match eyes {
            Eyes::Owner => own,
            Eyes::Others => LIBRARY_FOR_OTHERS,
        };
        let list = sqlx::query_as(list).bind(user);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// One page of the entries of those `reader` follows and may see, the last changed first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn feed(&mut self, reader: i32, slice: Slice) -> Result<Vec<FeedRow>> {
        let list = sqlx::query_as(FEED).bind(reader);
        let list = list
            .bind(slice.limit)
            .bind(slice.offset)
            .bind(slice.limit.saturating_add(slice.offset));
        let mut rows: Vec<FeedRow> = list.fetch_all(&mut *self.0).await?;
        let ids: Vec<i32> = rows.iter().map(|row| row.id).collect();
        for shown in self.shown_to_others(&ids).await? {
            if let Some(row) = rows.iter_mut().find(|row| row.id == shown.id) {
                shown.status().name().clone_into(&mut row.status);
                row.episodes_watched = shown.watched();
            }
        }
        Ok(rows)
    }
}
