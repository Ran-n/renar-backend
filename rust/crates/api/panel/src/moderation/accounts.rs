/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:09.912260
+ Revised: 	2026/12/28 06:30:06.871027
*/

//! Suspending, closing and reinstating accounts, and who may write reviews.
//!
//! Each is one transaction that holds the account's row, so a form sent twice finds the measure
//! in force instead of recording it twice, and a failure takes the decision back too.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, Route, patiently};
use renar_api_transfers::delete_export;
use renar_platform_database::Work;
use renar_platform_database::panel::{Action, Person, Reported};

use super::{Measure, Ruling, close, record};
use crate::acting::{Acting, Actor};
use crate::route::{Visit, button, form};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, numbered, person, refused};
use crate::users::back_to;

pub fn routes() -> [Route; 5] {
    [
        form("/admin/users/{user_id}/ban", ban),
        button("/admin/users/{user_id}/unban", unban),
        button("/admin/users/{user_id}/whitelist-review", allow_reviews),
        form("/admin/users/{user_id}/unwhitelist-review", forbid_reviews),
        form("/admin/users/{user_id}/delete", delete),
    ]
}

/// Nothing may leave the panel without an admin.
pub fn last_admin(name: &str) -> Stop {
    let why = format!("{name}: it is the last admin account; grant another admin first");
    ApiError::Explained(StatusCode::CONFLICT, why).into()
}

/// The account as it is now, held.
async fn held(work: &mut Work, user: &Person) -> Result<Person, Stop> {
    let held = work.lock_person(user.id).await?;
    held.ok_or_else(|| not_there("User not found"))
}

async fn ban(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    visit.acting(&admin).ban(id, &ruling).await?;
    Ok(visit.go_to("/users"))
}

async fn unban(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).unban(id).await?;
    Ok(visit.go_to("/users"))
}

async fn allow_reviews(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).allow_reviews(id).await?;
    Ok(back_to(&visit, id))
}

async fn forbid_reviews(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    visit.acting(&admin).forbid_reviews(id, &ruling).await?;
    Ok(back_to(&visit, id))
}

async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    visit.acting(&admin).delete_account(id, &ruling).await?;
    Ok(visit.go_to("/users"))
}

impl Acting<'_> {
    /// Signs the account out and keeps it out. Whoever reported the profile is told, and their
    /// reports are cleared; one that came since stays.
    ///
    /// # Errors
    ///
    /// When it isn't there, is banned already or is the last admin's, or the reason doesn't fit.
    pub async fn ban(self, id: i64, ruling: &Ruling) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        // The admins' rows are held before the account's, as everywhere.
        if work.is_last_admin(user.id).await? {
            return Err(last_admin(&user.username));
        }
        let user = held(&mut work, &user).await?;
        if user.banned {
            let why = "This account is already banned";
            return Err(refused(StatusCode::CONFLICT, why));
        }
        let action = Action::AccountSuspended;
        let reason = ruling.reason(action)?;
        let reporters = work.reporters_of(Reported::Profile, user.id).await?;
        let mut measure = Measure::on(&user, (action, reason));
        measure.details = &ruling.details;
        measure.reporters = &reporters;
        let who = self.who;
        let due = record(&mut work, who.name, &measure).await?;
        work.suspend(user.id, &format!("banned by admin={}", who.name))
            .await?;
        let profile = (Reported::Profile, user.id);
        work.clear_reports(profile, &reporters).await?;
        close(self.app, work, vec![due]).await?;
        tracing::info!("admin={who} banned user id={id}");
        Ok(())
    }

    /// Lets a banned account in again.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn unban(self, id: i64) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        work.unsuspend(user.id).await?;
        work.end_measure(user.id, Action::AccountSuspended).await?;
        work.commit().await?;
        tracing::info!("admin={} unbanned user id={id}", self.who);
        Ok(())
    }

    /// Gives the account the right to write reviews.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn allow_reviews(self, id: i64) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        let action = Action::ReviewRightsWithdrawn;
        work.end_measure(user.id, action).await?;
        work.allow_reviews(user.id).await?;
        work.commit().await?;
        let who = self.who;
        tracing::info!("admin={who} added user id={id} to reviewer whitelist");
        Ok(())
    }

    /// Takes the right to write reviews away; with a reason it is a measure, and they are told.
    ///
    /// # Errors
    ///
    /// When the account isn't there or has no such right, or the reason doesn't fit.
    pub async fn forbid_reviews(self, id: i64, ruling: &Ruling) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        let action = Action::ReviewRightsWithdrawn;
        let reason = ruling.optional_reason(action)?;
        let user = held(&mut work, &user).await?;
        if !work.forbid_reviews(user.id).await? {
            let why = "This account is not on the review whitelist";
            return Err(refused(StatusCode::CONFLICT, why));
        }
        let who = self.who;
        let mut due = Vec::new();
        if let Some(reason) = reason {
            let mut measure = Measure::on(&user, (action, reason));
            measure.details = &ruling.details;
            due.push(record(&mut work, who.name, &measure).await?);
        }
        close(self.app, work, due).await?;
        tracing::info!("admin={who} removed user id={id} from reviewer whitelist");
        Ok(())
    }

    /// Deletes the account with everything of its; with a reason it is a measure, and its owner
    /// and whoever reported the profile are told. It is done to its end, also when whoever asked closes
    /// the page: once the account is gone, nothing else knows of its files.
    ///
    /// # Errors
    ///
    /// When it isn't there or is the last admin's, or the reason doesn't fit.
    pub async fn delete_account(self, id: i64, ruling: &Ruling) -> Result<(), Stop> {
        let (app, name, ruling) = (self.app.clone(), self.who.name.to_owned(), ruling.clone());
        let by = self.who.id;
        let deletion = async move {
            let who = Actor {
                id: by,
                name: &name,
            };
            let acting = Acting { app: &app, who };
            acting.delete_whole(id, &ruling).await
        };
        self.app.to_the_end(deletion).await
    }

    /// The account, and then its files.
    async fn delete_whole(self, id: i64, ruling: &Ruling) -> Result<(), Stop> {
        // It holds the account before its library, the other way round than a request of its owner.
        let (user, pictures) = patiently(|| self.close_account(id, ruling)).await?;
        self.app.drop_pictures(pictures).await;
        // The copy of its data that the account had made is a file: it goes once the account is gone.
        delete_export(self.app, user).await;
        tracing::info!("deleted account id={user}");
        tracing::info!("admin={} deleted user id={id}", self.who);
        Ok(())
    }

    /// The decision and the deletion, in one transaction that gives way to requests. Gives the
    /// account's number and the pictures that were only its. The letters go out once it is committed.
    async fn close_account(self, id: i64, ruling: &Ruling) -> Result<(i32, Vec<i32>), Stop> {
        let mut work = self.app.database.begin_giving_way().await?;
        let user = person(&mut work, id).await?;
        if work.is_last_admin(user.id).await? {
            return Err(last_admin(&user.username));
        }
        let user = held(&mut work, &user).await?;
        let action = Action::AccountClosed;
        let who = self.who;
        let mut due = Vec::new();
        if let Some(reason) = ruling.optional_reason(action)? {
            let reporters = work.reporters_of(Reported::Profile, user.id).await?;
            let mut measure = Measure::on(&user, (action, reason));
            measure.details = &ruling.details;
            measure.reporters = &reporters;
            due.push(record(&mut work, who.name, &measure).await?);
        }
        let pictures = work.remove_account(user.id).await?;
        close(self.app, work, due).await?;
        Ok((user.id, pictures))
    }
}
