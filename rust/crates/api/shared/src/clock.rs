/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:59.510572
+ Revised: 	2026/12/29 18:33:54.460704
*/

//! The caller's own clock. The app sends how far it is from UTC, so a watch counts on the day it
//! was for whoever watched.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};

use crate::Asked;

/// In minutes: fourteen hours either way.
const FURTHEST: i32 = 840;

impl Asked {
    /// The minutes the caller's clock is ahead of UTC. None when they don't say, or say something
    /// that can't be: a watch is never refused for it.
    #[must_use]
    pub fn utc_offset(&self) -> Option<i32> {
        let given = self.header("x-utc-offset")?;
        let minutes = given.trim().parse().ok();
        let minutes = minutes.filter(|minutes: &i32| (-FURTHEST..=FURTHEST).contains(minutes));
        if minutes.is_none() {
            tracing::debug!("an X-UTC-Offset that can't be is passed over");
        }
        minutes
    }

    /// The day it is for the caller, `now`; in UTC when their app sends no clock. An episode that leaked is
    /// told as such until its day comes by this one.
    #[must_use]
    pub fn own_day(&self, now: DateTime<Utc>) -> NaiveDate {
        let ahead = TimeDelta::minutes(self.utc_offset().unwrap_or_default().into());
        (now + ahead).date_naive()
    }

    /// The day it is for the caller, `now`, or the day in UTC if that is later: an episode is out on
    /// its day wherever that begins first, and a watch is never refused for a clock that is behind.
    #[must_use]
    pub fn latest_day(&self, now: DateTime<Utc>) -> NaiveDate {
        renar_model_library::latest_day(now, self.utc_offset())
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::http::{HeaderMap, HeaderValue, Method, Uri};
    use chrono::{Datelike, TimeZone};

    use super::*;

    fn asked(offset: &'static str) -> Asked {
        let mut headers = HeaderMap::new();
        headers.insert("x-utc-offset", HeaderValue::from_static(offset));
        let socket = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        Asked::new((Method::GET, &Uri::from_static("/"), headers), socket)
    }

    #[test]
    fn a_day_begins_with_the_callers_clock_or_with_utc() {
        let now = Utc.with_ymd_and_hms(2026, 5, 1, 22, 30, 0).unwrap();
        let day = |offset| asked(offset).latest_day(now).day();
        assert_eq!(["120", "89", "0"].map(day), [2, 1, 1]);
        assert_eq!(["-840", "9999", "two"].map(day), [1, 1, 1]);
    }

    #[test]
    fn a_day_of_ones_own_can_be_the_one_before() {
        let now = Utc.with_ymd_and_hms(2026, 5, 2, 1, 30, 0).unwrap();
        let day = |offset| asked(offset).own_day(now).day();
        assert_eq!(["-91", "-90", "two", "120"].map(day), [1, 2, 2, 2]);
    }

    #[test]
    fn a_clock_that_cant_be_is_unknown() {
        let read = |given| asked(given).utc_offset();
        let read = ["120", " -840 ", "841", "two", ""].map(read);
        assert_eq!(read, [Some(120), Some(-840), None, None, None]);
    }
}
