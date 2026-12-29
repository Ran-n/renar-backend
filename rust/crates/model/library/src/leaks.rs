/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:20:16.727273
+ Revised: 	2026/12/29 16:20:16.727273
*/

//! When an episode counts as leaked: what others published of it before it was to air, and who has to
//! agree. And how often somebody should look.

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};

/// Ordinary releases are seen up to 18 hours before the day begins in UTC.
const TOO_SOON: TimeDelta = TimeDelta::hours(24);
/// What is older than this is a mistake: nobody has an episode so long before.
const TOO_OLD: TimeDelta = TimeDelta::days(60);
/// How many have to agree before the server decides by itself.
const ENOUGH: usize = 2;

/// Episodes that air within so many days are asked about each hour.
const NEAR: TimeDelta = TimeDelta::days(14);
/// And the ones after them, up to this many days ahead, once a day.
pub const FURTHEST_AHEAD: TimeDelta = TimeDelta::days(60);
/// A little less than the hour or the day, as a round takes a while itself.
const HOURLY: TimeDelta = TimeDelta::minutes(55);
const DAILY: TimeDelta = TimeDelta::hours(23);

/// Who gave a sign of an episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Witness {
    /// Somebody who uploaded subtitles, by their number there.
    Uploader(i64),
    /// Somebody who did without a name. All of them count as one, as they may be.
    Anonymous,
    /// A list of releases.
    Releases,
}

/// A sign that an episode is out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sign {
    /// Whose it is.
    pub by: Witness,
    /// Its moment.
    pub at: DateTime<Utc>,
}

/// What some signs say of an episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// None is early.
    Nothing,
    /// It may have leaked, first seen at this moment: somebody has to look.
    Suspected(DateTime<Utc>),
    /// It leaked, first seen at this moment: two agree.
    Leaked(DateTime<Utc>),
}

/// Judges the signs of an episode that airs on a day. Only those more than 24 hours before that day begins
/// in UTC count, and not more than 60 days before.
#[must_use]
pub fn judge(signs: &[Sign], air_date: NaiveDate) -> Verdict {
    let begins = air_date.and_time(NaiveTime::MIN).and_utc();
    let is_early = |sign: &&Sign| {
        let before = begins - sign.at;
        before > TOO_SOON && before <= TOO_OLD
    };
    let early: Vec<&Sign> = signs.iter().filter(is_early).collect();
    let Some(first) = early.iter().map(|sign| sign.at).min() else {
        return Verdict::Nothing;
    };
    let witnesses: BTreeSet<Witness> = early.iter().map(|sign| sign.by).collect();
    if witnesses.len() >= ENOUGH {
        Verdict::Leaked(first)
    } else {
        Verdict::Suspected(first)
    }
}

/// Whether it is time to ask again about episodes of which the next airs on a day.
#[must_use]
pub fn is_due(airs: NaiveDate, asked: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    let wait = if airs - now.date_naive() <= NEAR {
        HOURLY
    } else {
        DAILY
    };
    asked.is_none_or(|asked| now - asked >= wait)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 1, 1).expect("a day")
    }

    fn sign(by: Witness, before: TimeDelta) -> Sign {
        let begins = day().and_time(NaiveTime::MIN).and_utc();
        Sign {
            by,
            at: begins - before,
        }
    }

    #[test]
    fn only_what_is_more_than_a_day_and_at_most_sixty_early_is_a_sign() {
        let second = TimeDelta::seconds(1);
        for (before, is_early) in [
            (TimeDelta::zero(), false),
            (TOO_SOON, false),
            (TOO_SOON + second, true),
            (TOO_OLD, true),
            (TOO_OLD + second, false),
        ] {
            let sign = sign(Witness::Releases, before);
            let expected = if is_early {
                Verdict::Suspected(sign.at)
            } else {
                Verdict::Nothing
            };
            assert_eq!(judge(&[sign], day()), expected, "{before}");
        }
        assert_eq!(judge(&[], day()), Verdict::Nothing);
    }

    #[test]
    fn two_who_differ_have_to_agree() {
        use Witness::{Anonymous, Releases, Uploader};
        for (one, other, agree) in [
            (Uploader(1), Uploader(2), true),
            (Uploader(1), Uploader(1), false),
            (Uploader(1), Releases, true),
            (Anonymous, Releases, true),
            (Anonymous, Uploader(1), true),
            (Anonymous, Anonymous, false),
            (Releases, Releases, false),
        ] {
            let signs = [
                sign(one, TimeDelta::days(3)),
                sign(other, TimeDelta::days(5)),
            ];
            let first = signs[1].at;
            let expected = if agree {
                Verdict::Leaked(first)
            } else {
                Verdict::Suspected(first)
            };
            assert_eq!(judge(&signs, day()), expected, "{one:?} {other:?}");
        }
        // The second one came when it was about to air anyway.
        let late = [
            sign(Uploader(1), TimeDelta::days(3)),
            sign(Uploader(2), TimeDelta::hours(3)),
        ];
        assert_eq!(judge(&late, day()), Verdict::Suspected(late[0].at));
    }

    #[test]
    fn what_airs_soon_is_asked_about_each_hour_and_the_rest_once_a_day() {
        let now = day().and_time(NaiveTime::MIN).and_utc();
        let ago = |hours| Some(now - TimeDelta::hours(hours));
        for (days, asked, due) in [
            (14, None, true),
            (14, ago(1), true),
            (14, ago(0), false),
            (15, None, true),
            (15, ago(1), false),
            (15, ago(24), true),
        ] {
            let airs = day() + TimeDelta::days(days);
            assert_eq!(is_due(airs, asked, now), due, "{days} {asked:?}");
        }
    }
}
