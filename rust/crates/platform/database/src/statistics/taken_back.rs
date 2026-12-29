/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:15:51.363230
+ Revised: 	2026/12/29 16:15:51.363230
*/

//! Badges that go again, because the leak they were given for turned out to be none.

use crate::{Result, Work};

/// A level of a badge: its code, its title and its tier.
pub type LevelKey<'a> = (&'a str, Option<i32>, i32);

impl Work {
    /// Takes levels from an account. The place of one that was showcased goes to the best level it still
    /// has of that badge. Hold the account's row ([`Work::hold_badge_owner`]) first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn take_badges_back(&mut self, user: i32, levels: &[LevelKey<'_>]) -> Result<()> {
        if levels.is_empty() {
            return Ok(());
        }
        let codes: Vec<&str> = levels.iter().map(|level| level.0).collect();
        let titles: Vec<Option<i32>> = levels.iter().map(|level| level.1).collect();
        let tiers: Vec<i32> = levels.iter().map(|level| level.2).collect();
        let take = "DELETE FROM user_badges
            USING unnest($2::text[], $3::int[], $4::int[]) AS given (code, title, level)
            WHERE user_id = $1 AND badge_code = code AND title_id IS NOT DISTINCT FROM title
                AND tier = level
            RETURNING code, title, showcase_position";
        let take = sqlx::query_as(take).bind(user).bind(codes).bind(titles);
        let gone: Vec<(String, Option<i32>, Option<i32>)> =
            take.bind(tiers).fetch_all(&mut *self.0).await?;
        for (code, title, place) in gone {
            let Some(place) = place else { continue };
            let lower = "UPDATE user_badges SET showcase_position = $4 WHERE id = (
                SELECT id FROM user_badges WHERE user_id = $1 AND badge_code = $2
                    AND title_id IS NOT DISTINCT FROM $3 AND showcase_position IS NULL
                ORDER BY tier DESC LIMIT 1)";
            let lower = sqlx::query(lower).bind(user).bind(code).bind(title);
            lower.bind(place).execute(&mut *self.0).await?;
        }
        Ok(())
    }
}
