/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:14.269587
+ Revised: 	2026/12/28 09:32:42.597397
*/

//! Premium time and the verified badge.

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use renar_api_shared::{Day, Fields, Flag, Whole};
use renar_platform_database::panel::Verdict;

use super::back_to;
use crate::acting::Acting;
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, numbered, person, refused};

/// Premium has no "forever" of its own: this moment stands for it.
const FOREVER: Option<NaiveDate> = NaiveDate::from_ymd_opt(9999, 1, 1);

fn forever() -> DateTime<Utc> {
    let forever = FOREVER.map(|day| day.and_time(NaiveTime::MIN).and_utc());
    forever.unwrap_or(DateTime::<Utc>::MAX_UTC)
}

/// Whether premium until then is premium for good.
#[must_use]
pub fn is_forever(until: DateTime<Utc>) -> bool {
    until >= forever()
}

/// How long to give: more days, until a day, or for good.
pub struct Grant {
    /// So many days more.
    pub days: Option<i64>,
    /// Until this day; it goes before the days.
    pub until: Option<NaiveDate>,
    /// For good; it goes before both.
    pub forever: bool,
}

impl Grant {
    fn read(form: &mut Fields) -> Self {
        Self {
            days: form.optional("days", &Whole::from(1)),
            until: form.optional("until_date", &Day),
            forever: form.or("forever", &Flag, false),
        }
    }

    /// When premium ends then, for an account that has it until `present`.
    fn ends(
        &self,
        present: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, &'static str> {
        if self.forever {
            return Ok(forever());
        }
        if let Some(day) = self.until {
            let until = day.and_time(NaiveTime::MIN).and_utc();
            let is_ahead = until > now;
            return is_ahead
                .then_some(until)
                .ok_or("until_date must be in the future");
        }
        let days = self
            .days
            .ok_or("one of days, until_date, forever is required")?;
        if days < 1 {
            return Err("days must be at least 1");
        }
        // What is left is kept; what lapsed begins again now.
        let from = present.filter(|until| *until > now).unwrap_or(now);
        if days < (forever() - from).num_days() {
            Ok(from + TimeDelta::days(days))
        } else {
            Ok(from.max(forever()))
        }
    }
}

/// `POST /admin/users/{user_id}/premium`
pub async fn grant(mut visit: Visit, admin: Admin) -> Shown {
    let (id, grant) = numbered(&mut visit, "user_id", Grant::read)?;
    visit.acting(&admin).grant_premium(id, &grant).await?;
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/premium/revoke`
pub async fn revoke(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).revoke_premium(id).await?;
    Ok(back_to(&visit, id))
}

async fn judge(mut visit: Visit, admin: Admin, verdict: Verdict) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).judge_verified(id, verdict).await?;
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/verify`
pub async fn verify(visit: Visit, admin: Admin) -> Shown {
    judge(visit, admin, Verdict::Granted).await
}

/// `POST /admin/users/{user_id}/unverify`
pub async fn unverify(visit: Visit, admin: Admin) -> Shown {
    judge(visit, admin, Verdict::Revoked).await
}

/// `POST /admin/users/{user_id}/verify/deny`
pub async fn deny(visit: Visit, admin: Admin) -> Shown {
    judge(visit, admin, Verdict::Denied).await
}

impl Acting<'_> {
    /// Gives the account premium, and says until when it has it.
    ///
    /// # Errors
    ///
    /// When it isn't there, or nothing says for how long.
    pub async fn grant_premium(self, id: i64, grant: &Grant) -> Result<DateTime<Utc>, Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        // Held, or two grants at once would add their days to the same end.
        let held = work.lock_account(user.id).await?;
        let held = held.ok_or_else(|| not_there("User not found"))?;
        let until = grant.ends(held.premium_until, Utc::now());
        let until = until.map_err(|why| refused(StatusCode::UNPROCESSABLE_ENTITY, why))?;
        work.set_premium(user.id, Some(until)).await?;
        work.commit().await?;
        let (who, end) = (self.who, until.to_rfc3339());
        tracing::info!("admin={who} granted premium to user id={id} (until {end})");
        Ok(until)
    }

    /// Ends the account's premium.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn revoke_premium(self, id: i64) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        work.set_premium(user.id, None).await?;
        work.commit().await?;
        tracing::info!("admin={} revoked premium for user id={id}", self.who);
        Ok(())
    }

    /// Gives or takes the check mark, or refuses a request for it.
    ///
    /// # Errors
    ///
    /// When the account isn't there.
    pub async fn judge_verified(self, id: i64, verdict: Verdict) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        work.judge_verified(user.id, verdict).await?;
        work.commit().await?;
        let done = match verdict {
            Verdict::Granted => "verified",
            Verdict::Revoked => "unverified",
            Verdict::Denied => "denied verification request for",
        };
        tracing::info!("admin={} {done} user id={id}", self.who);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).expect("a moment")
    }

    fn days(days: i64) -> Grant {
        Grant {
            days: Some(days),
            until: None,
            forever: false,
        }
    }

    #[test]
    fn days_are_added_to_what_is_left() {
        let (now, day) = (moment(1_790_000_000), TimeDelta::days(1));
        assert_eq!(days(2).ends(None, now), Ok(now + day * 2));
        assert_eq!(days(2).ends(Some(now - day), now), Ok(now + day * 2));
        assert_eq!(days(2).ends(Some(now + day), now), Ok(now + day * 3));
    }

    #[test]
    fn no_days_are_no_grant() {
        for none in [0, -1, i64::MIN] {
            let given = days(none).ends(None, moment(1_790_000_000));
            assert_eq!(given, Err("days must be at least 1"));
        }
    }

    #[test]
    fn more_days_than_there_are_is_for_good() {
        let now = moment(1_790_000_000);
        for (grant, present) in [(i64::MAX, None), (1, Some(forever())), (3_000_000, None)] {
            assert_eq!(days(grant).ends(present, now), Ok(forever()));
        }
    }

    #[test]
    fn forever_goes_before_a_day_and_a_day_before_days() {
        let now = moment(1_790_000_000);
        let mut grant = days(3);
        grant.until = Some(now.date_naive());
        assert_eq!(
            grant.ends(None, now),
            Err("until_date must be in the future")
        );
        grant.forever = true;
        assert_eq!(grant.ends(None, now), Ok(forever()));
        grant = Grant {
            days: None,
            until: None,
            forever: false,
        };
        let nothing = Err("one of days, until_date, forever is required");
        assert_eq!(grant.ends(None, now), nothing);
    }
}
