/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:08.791145
+ Revised: 	2026/12/28 15:01:06.159451
*/

//! The charts of the panel's pages, drawn on the server.

use std::collections::HashMap;

use axum::http::Method;
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use renar_platform_database::panel::{DayCount, EndpointCount, PanelRole};

use crate::roles::may_open;
use crate::route::in_query;

/// The days a daily chart shows.
pub const DAYS: u16 = 30;
/// Each day's place and its bar's width, the height of the bars and the room above them.
const SLOT: f64 = 11.0;
const BAR: f64 = 9.0;
const HEIGHT: f64 = 80.0;
const TOP: f64 = 12.0;
const RADIUS: f64 = 3.0;

/// A day's bar.
pub struct Bar {
    pub path: String,
    pub tip: String,
}

/// How much of something there was on each of the last days.
pub struct Daily {
    pub title: &'static str,
    pub total: i64,
    pub peak: i64,
    pub bars: Vec<Bar>,
    pub first_day: String,
    /// Where the page says more, and what the link is called.
    pub more: Option<(String, &'static str)>,
}

fn amount(count: i64) -> f64 {
    f64::from(u32::try_from(count.max(0)).unwrap_or(u32::MAX))
}

/// How much of the longest bar a count fills, in percent.
fn percent(count: i64, most: i64) -> String {
    format!("{:.0}", amount(count) / amount(most.max(1)) * 100.0)
}

fn day_name(day: NaiveDate) -> String {
    day.format("%b %-d").to_string()
}

/// A column that is round at the top only.
fn column(x: f64, height: f64) -> String {
    let y = TOP + HEIGHT - height;
    let r = RADIUS.min(BAR / 2.0).min(height);
    let (right, floor) = (x + BAR, y + height);
    format!(
        "M{x:.1},{floor:.1} L{x:.1},{:.1} Q{x:.1},{y:.1} {:.1},{y:.1} L{:.1},{y:.1} \
         Q{right:.1},{y:.1} {right:.1},{:.1} L{right:.1},{floor:.1} Z",
        y + r,
        x + r,
        right - r,
        y + r
    )
}

/// The first of the days that a chart shows.
pub fn first_day(now: DateTime<Utc>) -> NaiveDate {
    now.date_naive() - TimeDelta::days(i64::from(DAYS) - 1)
}

/// The moment its counts begin.
pub fn since(now: DateTime<Utc>) -> DateTime<Utc> {
    first_day(now).and_time(NaiveTime::MIN).and_utc()
}

impl Daily {
    /// A chart of these counts up to `now`; `unit` is what is counted.
    pub fn new(
        (title, unit): (&'static str, &str),
        counts: &[DayCount],
        now: DateTime<Utc>,
    ) -> Self {
        let first = first_day(now);
        let counts: HashMap<NaiveDate, i64> = counts.iter().copied().collect();
        let shown = first.iter_days().take(usize::from(DAYS));
        let days: Vec<DayCount> = shown
            .map(|day| (day, counts.get(&day).copied().unwrap_or(0)))
            .collect();
        let peak = days.iter().map(|(_, count)| *count).max().unwrap_or(0);
        let bars = (0..DAYS).zip(&days).filter(|(_, (_, count))| *count > 0);
        let bars = bars.map(|(place, (day, count))| {
            let x = f64::from(place) * SLOT + (SLOT - BAR) / 2.0;
            // A single event stays visible.
            let height = (amount(*count) / amount(peak) * HEIGHT).max(2.0);
            Bar {
                path: column(x, height),
                tip: format!("{}: {count} {unit}", day_name(*day)),
            }
        });
        Self {
            title,
            total: days.iter().map(|(_, count)| count).sum(),
            peak,
            bars: bars.collect(),
            first_day: day_name(first),
            more: None,
        }
    }
}

/// A row of a chart with horizontal bars.
pub struct Row {
    pub label: String,
    pub count: i64,
    pub percent: String,
    /// Where its name leads.
    pub link: Option<String>,
}

/// Counts of a few things by name.
pub struct Breakdown {
    pub title: &'static str,
    pub unit: &'static str,
    pub total: i64,
    pub rows: Vec<Row>,
    /// What is said in place of no rows.
    pub empty: &'static str,
    /// Whether the names begin with a capital.
    pub is_capped: bool,
}

/// A name, its count and where it leads.
pub type Counted = (String, i64, Option<String>);

impl Breakdown {
    pub fn new((title, unit): (&'static str, &'static str), counts: Vec<Counted>) -> Self {
        let most = counts.iter().map(|(_, count, _)| *count).max().unwrap_or(0);
        let total = counts.iter().map(|(_, count, _)| count).sum();
        let row = |(label, count, link): Counted| Row {
            label,
            count,
            percent: percent(count, most),
            link,
        };
        let rows = if most == 0 { Vec::new() } else { counts };
        Self {
            title,
            unit,
            total,
            rows: rows.into_iter().map(row).collect(),
            empty: "No items yet",
            is_capped: true,
        }
    }
}

/// A route of the server and how often it was called.
pub struct Endpoint {
    pub method: String,
    /// The class that colours the method.
    pub class: &'static str,
    pub path: String,
    pub count: i64,
    pub percent: String,
    /// Who called it, for those who may see that.
    pub link: Option<String>,
}

/// The calls of each route.
pub struct Endpoints {
    pub summary: String,
    pub rows: Vec<Endpoint>,
}

fn class_of(method: &str) -> &'static str {
    match method.to_uppercase().as_str() {
        "GET" => "ep-get",
        "POST" => "ep-post",
        "PUT" => "ep-put",
        "PATCH" => "ep-patch",
        "DELETE" => "ep-delete",
        _ => "",
    }
}

impl Endpoints {
    /// The chart of these; `root` is where the panel is, and `role` that of whoever looks.
    pub fn new((root, role): (&str, PanelRole), counts: Vec<EndpointCount>) -> Self {
        let is_linked = may_open(role, &Method::GET, "/usage/endpoint");
        let most = counts.iter().map(|(_, _, count)| *count).max().unwrap_or(0);
        let total: i64 = counts.iter().map(|(_, _, count)| count).sum();
        let summary = format!("{total} requests across {} endpoints", counts.len());
        let row = |(method, path, count): EndpointCount| {
            let (asked, at) = (in_query(&method), in_query(&path));
            Endpoint {
                class: class_of(&method),
                percent: percent(count, most),
                link: is_linked.then(|| format!("{root}/usage/endpoint?method={asked}&path={at}")),
                method,
                path,
                count,
            }
        };
        let counts = if most == 0 { Vec::new() } else { counts };
        Self {
            summary,
            rows: counts.into_iter().map(row).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_784_192_700, 0).expect("a moment")
    }

    #[test]
    fn a_chart_shows_the_last_thirty_days() {
        let now = now();
        let day = |ago| now.date_naive() - TimeDelta::days(ago);
        let counts = [(day(0), 4), (day(29), 1), (day(30), 50)];
        let chart = Daily::new(("Logins", "logins"), &counts, now);
        assert_eq!((chart.total, chart.peak, chart.bars.len()), (5, 4, 2));
        assert_eq!(chart.first_day, "Jun 17");
        assert_eq!(chart.bars[0].tip, "Jun 17: 1 logins");
        let whole = "M320.0,92.0 L320.0,15.0 Q320.0,12.0 323.0,12.0 L326.0,12.0 \
                     Q329.0,12.0 329.0,15.0 L329.0,92.0 Z";
        assert_eq!(chart.bars[1].path, whole);
    }

    #[test]
    fn a_route_leads_to_its_callers() {
        let counts = vec![
            ("GET".to_owned(), "/media/{id}".to_owned(), 3),
            ("POST".to_owned(), "/a&b".to_owned(), 1),
        ];
        let chart = Endpoints::new(("/admin", PanelRole::Admin), counts);
        assert_eq!(chart.summary, "4 requests across 2 endpoints");
        let link = "/admin/usage/endpoint?method=GET&path=%2Fmedia%2F%7Bid%7D";
        assert_eq!(chart.rows[0].link.as_deref(), Some(link));
        assert_eq!(
            (chart.rows[1].class, chart.rows[1].percent.as_str()),
            ("ep-post", "33")
        );
    }
}
