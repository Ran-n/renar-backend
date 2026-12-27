/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.160827
+ Revised: 	2026/12/27 18:12:53.074630
*/

//! What the watch history says: the last week and month, weekdays and streaks.

use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc, Weekday};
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

/// A weekday as answers name it.
fn day_name(day: Weekday) -> String {
    let name = match day {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    };
    name.to_owned()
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
        // Named once counted: naming the day of each watch took longer than all the rest.
        let mut by_weekday = Counts::default();
        let week = clock.now - TimeDelta::days(7);
        let month = clock.now - TimeDelta::days(30);
        for watch in episodes.iter().filter(|watch| !watch.is_guess) {
            let day = clock.day(watch.at, watch.offset);
            days.push(day);
            by_weekday.add(&day.weekday(), 1);
            activity.episodes_last_7_days += i64::from(watch.at >= week);
            activity.episodes_last_30_days += i64::from(watch.at >= month);
        }
        activity.by_weekday = by_weekday.named(day_name);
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_weekdays_are_named_in_the_order_they_were_first_watched_on() {
        let sunday: DateTime<Utc> = "2026-12-27T12:00:00Z".parse().expect("a moment");
        let watch = |days: i64| Watched {
            at: sunday + TimeDelta::days(days),
            offset: None,
            is_guess: false,
        };
        let clock = Clock {
            now: sunday,
            utc_offset: 0,
        };
        let watches: Vec<Watched> = (0..8).map(watch).collect();
        let activity = Activity::of((&watches, &[]), clock);
        assert_eq!(activity.most_active_day.as_deref(), Some("Sunday"));
        let expected = json!({"Sunday": 2, "Monday": 1, "Tuesday": 1, "Wednesday": 1,
            "Thursday": 1, "Friday": 1, "Saturday": 1});
        let told = serde_json::to_string(&activity.by_weekday).expect("a text");
        assert_eq!(told, expected.to_string());
    }
}
