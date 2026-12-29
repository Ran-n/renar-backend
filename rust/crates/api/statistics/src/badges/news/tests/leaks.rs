/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:43:44.575167
+ Revised: 	2026/12/29 16:43:44.575167
*/

//! Episodes that get out before their day, as a part of a life.

use chrono::TimeDelta;

use super::Life;

impl Life {
    /// An episode that gets out before its day and is watched then, or a leak that was none after all, or
    /// was one all the same.
    pub(super) fn leak(&mut self) -> String {
        let show = self.chance.one(&["1", "2", "4"]);
        let (now, today) = (self.now, self.now.date_naive());
        match self.chance.below(4) {
            0 => format!(
                "UPDATE episode_leaks SET refused_at = '{now}'
                WHERE title_id = {show} AND refused_at IS NULL;"
            ),
            1 => format!(
                "UPDATE episode_leaks SET opened_at = '{now}', refused_at = NULL
                WHERE title_id = {show} AND refused_at IS NOT NULL;"
            ),
            _ => {
                self.now += TimeDelta::hours(self.chance.between(0, 40));
                let at = self.now;
                format!(
                    "INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, opened_at)
                    SELECT title_id, season, episode_number, '{now}', '{now}' FROM episodes
                    WHERE title_id = {show} AND air_date > date '{today}' + 1
                    ORDER BY air_date, season LIMIT 1 ON CONFLICT DO NOTHING;
                    INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
                    SELECT m.id, season, episode_number, '{at}', 'marked'
                    FROM episode_leaks JOIN media_items m USING (title_id)
                    WHERE user_id = {{u}} AND title_id = {show} AND refused_at IS NULL
                    ORDER BY opened_at DESC, season, episode_number LIMIT 1;"
                )
            }
        }
    }
}
