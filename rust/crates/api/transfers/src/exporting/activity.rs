/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.343017
+ Revised: 	2026/12/25 19:45:11.900327
*/

//! What the server noted down of an account's doings.

use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::ApiError;
use renar_platform_database::Work;
use renar_platform_database::transfers::{ExportedNotification, Reaction, Report, RequestsOfPath};
use serde::Serialize;

use super::write::{iso, isos};

#[derive(Serialize)]
struct CommentReaction {
    comment_id: i32,
    value: i32,
}

#[derive(Serialize)]
struct ReviewReaction {
    review_id: i32,
    value: i32,
}

/// A report, naming what was reported by its number: the rest is somebody else's.
#[derive(Serialize)]
struct ReportOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    comment_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<i32>,
    reason: String,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
}

/// What reports are about.
#[derive(Clone, Copy)]
enum About {
    Comments,
    Reviews,
    Accounts,
}

fn reports(about: About, reports: Vec<Report>) -> Vec<ReportOut> {
    let out = |report: Report| {
        let id = Some(report.id);
        let (comment_id, review_id, user_id) = match about {
            About::Comments => (id, None, None),
            About::Reviews => (None, id, None),
            About::Accounts => (None, None, id),
        };
        ReportOut {
            comment_id,
            review_id,
            user_id,
            reason: report.reason,
            created_at: report.created_at,
        }
    };
    reports.into_iter().map(out).collect()
}

#[derive(Serialize)]
struct NotificationOut {
    kind: String,
    title: String,
    body: String,
    read: bool,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
}

impl From<ExportedNotification> for NotificationOut {
    fn from(told: ExportedNotification) -> Self {
        Self {
            kind: told.kind,
            title: told.title,
            body: told.body,
            read: told.read,
            created_at: told.created_at,
        }
    }
}

#[derive(Serialize)]
struct DayOut {
    day: NaiveDate,
    count: i32,
}

#[derive(Serialize)]
struct PathOut {
    method: String,
    path: String,
    count: i32,
    #[serde(serialize_with = "iso")]
    last_at: DateTime<Utc>,
}

impl From<RequestsOfPath> for PathOut {
    fn from(asked: RequestsOfPath) -> Self {
        Self {
            method: asked.method,
            path: asked.path,
            count: asked.count,
            last_at: asked.last_at,
        }
    }
}

#[derive(Serialize)]
pub struct ActivityOut {
    comment_reactions: Vec<CommentReaction>,
    review_reactions: Vec<ReviewReaction>,
    comment_reports: Vec<ReportOut>,
    review_reports: Vec<ReportOut>,
    profile_reports: Vec<ReportOut>,
    notifications: Vec<NotificationOut>,
    #[serde(serialize_with = "isos")]
    logins: Vec<DateTime<Utc>>,
    requests_per_day: Vec<DayOut>,
    requests_per_endpoint: Vec<PathOut>,
}

/// What the account did, as far as the server notes it down.
pub async fn activity(work: &mut Work, user: i32) -> Result<ActivityOut, ApiError> {
    let comments = work.comment_reactions_of(user).await?.into_iter();
    let comments = comments.map(|Reaction { id, value }| CommentReaction {
        comment_id: id,
        value,
    });
    let reviews = work.review_reactions_of(user).await?.into_iter();
    let reviews = reviews.map(|Reaction { id, value }| ReviewReaction {
        review_id: id,
        value,
    });
    let told = work.exported_notifications(user).await?.into_iter();
    let days = work.exported_days(user).await?.into_iter();
    let paths = work.exported_paths(user).await?.into_iter();
    Ok(ActivityOut {
        comment_reactions: comments.collect(),
        review_reactions: reviews.collect(),
        comment_reports: reports(About::Comments, work.comment_reports_of(user).await?),
        review_reports: reports(About::Reviews, work.review_reports_of(user).await?),
        profile_reports: reports(About::Accounts, work.account_reports_of(user).await?),
        notifications: told.map(NotificationOut::from).collect(),
        logins: work.exported_logins(user).await?,
        requests_per_day: days.map(|(day, count)| DayOut { day, count }).collect(),
        requests_per_endpoint: paths.map(PathOut::from).collect(),
    })
}
