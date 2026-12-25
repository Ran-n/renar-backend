/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.118030
+ Revised: 	2026/12/25 16:38:48.713000
*/

//! What a change of a series makes of the entries of everyone who has it.

use chrono::Utc;
use renar_model_library::{Cause, Standing, Status, has_ended};
use sqlx::FromRow;

use crate::titles::Title;
use crate::{Result, Work};

#[derive(FromRow)]
struct Row {
    id: i32,
    status: String,
    watched: i32,
    specials: i64,
}

impl Work {
    /// How many episodes of a series were shown, the specials aside. None when its episodes aren't
    /// known yet: the number the catalogue announces must do then, though it counts some that are
    /// still to come.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn shown_episodes(&mut self, title: i32) -> Result<Option<i32>> {
        let count = "SELECT count(*)::int AS known,
                (count(*) FILTER (WHERE air_date <= $2))::int AS shown
            FROM episodes WHERE title_id = $1 AND season > 0";
        let count = sqlx::query_as(count)
            .bind(title)
            .bind(Utc::now().date_naive());
        let (known, shown): (i32, i32) = count.fetch_one(&mut *self.0).await?;
        Ok((known > 0).then_some(shown))
    }

    /// Looks again at the status of everyone who is watching a series or has finished it, after
    /// the catalogue said that it ended or goes on.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settle_entries(&mut self, title: &Title) -> Result<()> {
        let list = "SELECT id, status::text AS status, episodes_watched AS watched,
                (SELECT count(*) FROM episode_watches WHERE media_item_id = media_items.id
                    AND season <= 0) AS specials
            FROM media_items WHERE title_id = $1 AND status IN ('watching', 'completed')";
        let list = sqlx::query_as(list).bind(title.id);
        let rows: Vec<Row> = list.fetch_all(&mut *self.0).await?;
        let shown = self.shown_episodes(title.id).await?;
        for row in rows {
            let Some(status) = Status::named(&row.status) else {
                continue;
            };
            let standing = Standing {
                status,
                watched: row.watched,
                specials: i32::try_from(row.specials).unwrap_or(i32::MAX),
                total: shown.or(title.total_episodes),
                is_airing: !has_ended(title.show_status.as_deref()),
            };
            let settled = standing.settled(Cause::Catalogue);
            if settled != status {
                tracing::info!(
                    "entry {} of title {} is now {}",
                    row.id,
                    title.id,
                    settled.name()
                );
                self.set_status(row.id, settled).await?;
            }
        }
        Ok(())
    }

    async fn set_status(&mut self, entry: i32, status: Status) -> Result<()> {
        let set = "UPDATE media_items SET status = $2::watchstatus, updated_at = $3 WHERE id = $1";
        let set = sqlx::query(set)
            .bind(entry)
            .bind(status.name())
            .bind(Utc::now());
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}
