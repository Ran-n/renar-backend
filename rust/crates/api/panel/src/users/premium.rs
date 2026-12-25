/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:14.269587
+ Revised: 	2026/12/25 18:17:14.269587
*/

//! Premium time and the verified badge.

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use renar_api_shared::{Day, Fields, Flag, Whole};
use renar_platform_database::panel::Verdict;

use super::back_to;
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{number, numbered, person, refused};

/// Premium has no "forever" of its own: this moment stands for it.
const FOREVER: Option<NaiveDate> = NaiveDate::from_ymd_opt(9999, 1, 1);

fn forever() -> DateTime<Utc> {
    let forever = FOREVER.map(|day| day.and_time(NaiveTime::MIN).and_utc());
    forever.unwrap_or(DateTime::<Utc>::MAX_UTC)
}

pub fn is_forever(until: DateTime<Utc>) -> bool {
    until >= forever()
}

/// How long to give: more days, until a day, or for good.
struct Grant {
    days: Option<i64>,
    until: Option<NaiveDate>,
    forever: bool,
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
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    let present = work.account(user.id).await?;
    let present = present.and_then(|account| account.premium_until);
    let until = grant.ends(present, Utc::now());
    let until = until.map_err(|why| refused(StatusCode::UNPROCESSABLE_ENTITY, why))?;
    work.set_premium(user.id, Some(until)).await?;
    work.commit().await?;
    let (who, name, until) = (&admin.username, &user.username, until.to_rfc3339());
    tracing::info!("admin={who} granted premium to user id={id} username={name} (until {until})");
    Ok(back_to(&visit, user.id))
}

/// `POST /admin/users/{user_id}/premium/revoke`
pub async fn revoke(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    work.set_premium(user.id, None).await?;
    work.commit().await?;
    tracing::info!("admin={} revoked premium for user id={id}", admin.username);
    Ok(back_to(&visit, user.id))
}

async fn judge(visit: &mut Visit, verdict: Verdict) -> Result<i32, Stop> {
    let id = number(visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    work.judge_verified(user.id, verdict).await?;
    work.commit().await?;
    Ok(user.id)
}

/// `POST /admin/users/{user_id}/verify`
pub async fn verify(mut visit: Visit, admin: Admin) -> Shown {
    let id = judge(&mut visit, Verdict::Granted).await?;
    tracing::info!("admin={} verified user id={id}", admin.username);
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/unverify`
pub async fn unverify(mut visit: Visit, admin: Admin) -> Shown {
    let id = judge(&mut visit, Verdict::Revoked).await?;
    tracing::info!("admin={} unverified user id={id}", admin.username);
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/verify/deny`
pub async fn deny(mut visit: Visit, admin: Admin) -> Shown {
    let id = judge(&mut visit, Verdict::Denied).await?;
    let who = &admin.username;
    tracing::info!("admin={who} denied verification request for user id={id}");
    Ok(back_to(&visit, id))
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
