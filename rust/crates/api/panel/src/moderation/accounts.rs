/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:09.912260
+ Revised: 	2026/12/25 18:17:09.912260
*/

//! Suspending, closing and reinstating accounts, and who may write reviews.
//!
//! Each is one transaction that holds the account's row, so a form sent twice finds the measure
//! in force instead of recording it twice, and a failure takes the decision back too.

use axum::http::StatusCode;
use axum::response::Response;
use renar_api_shared::{ApiError, Route};
use renar_platform_database::Work;
use renar_platform_database::panel::{Action, Person, Reported};

use super::{Measure, Ruling, close, record};
use crate::route::{Visit, button, form};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, numbered, person, refused};

pub fn routes() -> [Route; 5] {
    [
        form("/admin/users/{user_id}/ban", ban),
        button("/admin/users/{user_id}/unban", unban),
        button("/admin/users/{user_id}/whitelist-review", allow_reviews),
        form("/admin/users/{user_id}/unwhitelist-review", forbid_reviews),
        form("/admin/users/{user_id}/delete", delete),
    ]
}

fn last_admin(name: &str) -> Stop {
    let why = format!("{name}: it is the last admin account; grant another admin first");
    ApiError::Explained(StatusCode::CONFLICT, why).into()
}

/// The account as it is now, held.
async fn held(work: &mut Work, user: &Person) -> Result<Person, Stop> {
    let held = work.lock_person(user.id).await?;
    held.ok_or_else(|| not_there("User not found"))
}

fn to_account(visit: &Visit, user: &Person) -> Response {
    visit.go_to(&format!("/users/{}", user.id))
}

/// Signs the account out and keeps it out. Whoever reported the profile is told, and their
/// reports are cleared; one that came since stays.
async fn ban(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    // The admins' rows are held before the account's, as everywhere.
    if work.is_last_unbanned_admin(user.id).await? {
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
    let who = &admin.username;
    let due = record(&mut work, who, &measure).await?;
    work.suspend(user.id, &format!("banned by admin={who}"))
        .await?;
    let profile = (Reported::Profile, user.id);
    work.clear_reports(profile, &reporters).await?;
    close(&visit.app, work, vec![due]).await?;
    tracing::info!("admin={who} banned user id={id}");
    Ok(visit.go_to("/users"))
}

async fn unban(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    work.unsuspend(user.id).await?;
    work.end_measure(user.id, Action::AccountSuspended).await?;
    work.commit().await?;
    tracing::info!("admin={} unbanned user id={id}", admin.username);
    Ok(visit.go_to("/users"))
}

async fn allow_reviews(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    let action = Action::ReviewRightsWithdrawn;
    work.end_measure(user.id, action).await?;
    work.allow_reviews(user.id).await?;
    work.commit().await?;
    let who = &admin.username;
    tracing::info!("admin={who} added user id={id} to reviewer whitelist");
    Ok(to_account(&visit, &user))
}

/// Takes the right to write reviews away; with a reason it is a measure, and they are told.
async fn forbid_reviews(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    let action = Action::ReviewRightsWithdrawn;
    let reason = ruling.optional_reason(action)?;
    let user = held(&mut work, &user).await?;
    if !work.forbid_reviews(user.id).await? {
        let why = "This account is not on the review whitelist";
        return Err(refused(StatusCode::CONFLICT, why));
    }
    let who = &admin.username;
    let mut due = Vec::new();
    if let Some(reason) = reason {
        let mut measure = Measure::on(&user, (action, reason));
        measure.details = &ruling.details;
        due.push(record(&mut work, who, &measure).await?);
    }
    close(&visit.app, work, due).await?;
    tracing::info!("admin={who} removed user id={id} from reviewer whitelist");
    Ok(to_account(&visit, &user))
}

/// Deletes the account with everything of its; with a reason it is a measure, and its owner and
/// whoever reported the profile are told.
async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    if work.is_last_admin(user.id).await? {
        return Err(last_admin(&user.username));
    }
    let user = held(&mut work, &user).await?;
    let action = Action::AccountClosed;
    let who = &admin.username;
    let mut due = Vec::new();
    if let Some(reason) = ruling.optional_reason(action)? {
        let reporters = work.reporters_of(Reported::Profile, user.id).await?;
        let mut measure = Measure::on(&user, (action, reason));
        measure.details = &ruling.details;
        measure.reporters = &reporters;
        due.push(record(&mut work, who, &measure).await?);
    }
    let pictures = work.remove_account(user.id).await?;
    close(&visit.app, work, due).await?;
    visit.app.drop_pictures(pictures).await;
    remove_export(&visit, user.id).await;
    tracing::info!("deleted account id={}", user.id);
    tracing::info!("admin={who} deleted user id={id}");
    Ok(visit.go_to("/users"))
}

/// The copy of its data that the account had made is a file, so it goes only once the account is
/// gone.
async fn remove_export(visit: &Visit, id: i32) {
    let exports = visit.app.settings.media_dir.join("exports");
    let removed = tokio::fs::remove_file(exports.join(format!("{id}.7z"))).await;
    if let Err(error) = removed
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::error!("the export of the deleted account {id} can't be removed: {error}");
    }
}
