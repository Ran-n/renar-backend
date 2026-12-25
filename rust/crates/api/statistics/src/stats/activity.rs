/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.160827
+ Revised: 	2026/12/25 17:24:59.508618
*/

//! What the watch history says: the last week and month, weekdays and streaks.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Watched;
use serde::Serialize;

use crate::counts::Counts;
use crate::streak::last_run;

/// The request's moment, and the minutes the caller's clock is ahead of UTC.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    /// Now.
    pub now: DateTime<Utc>,
    /// For watches that carry no offset of their own.
    pub utc_offset: i16,
}

impl Clock {
    /// The day a moment fell on for whoever saw it.
    fn day(self, at: DateTime<Utc>, offset: Option<i16>) -> NaiveDate {
        let minutes = offset.unwrap_or(self.utc_offset);
        (at + TimeDelta::minutes(minutes.into())).date_naive()
    }
}

/// See the module. A watch whose date is a guess makes no streak, weekday or recent day.
#[derive(Serialize, Default)]
pub struct Activity {
    episodes_last_7_days: i64,
    episodes_last_30_days: i64,
    current_streak_days: i32,
    longest_streak_days: i32,
    most_active_day: Option<String>,
    #[serde(rename = "activity_by_weekday")]
    by_weekday: Counts<String>,
}

impl Activity {
    /// Of the episodes watched and the books and films finished: a finish makes a streak day,
    /// but is no episode.
    pub fn of((episodes, finishes): (&[Watched], &[Watched]), clock: Clock) -> Self {
        let mut activity = Self::default();
        let mut days = Vec::new();
        for watch in episodes.iter().filter(|watch| !watch.is_guess) {
            let day = clock.day(watch.at, watch.offset);
            days.push(day);
            activity.by_weekday.add(&day.format("%A").to_string(), 1);
            let week = clock.now - TimeDelta::days(7);
            let month = clock.now - TimeDelta::days(30);
            activity.episodes_last_7_days += i64::from(watch.at >= week);
            activity.episodes_last_30_days += i64::from(watch.at >= month);
        }
        let done = finishes.iter().filter(|watch| !watch.is_guess);
        days.extend(done.map(|watch| clock.day(watch.at, watch.offset)));
        if let Some(run) = last_run(days) {
            let today = clock.day(clock.now, None);
            activity.current_streak_days = run.current(today);
            activity.longest_streak_days = run.longest;
        }
        let most = activity.by_weekday.most_common(1).into_iter().next();
        activity.most_active_day = most.map(|(day, _)| day);
        activity
    }
}
