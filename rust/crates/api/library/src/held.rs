/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:42:53.191914
+ Revised: 	2026/12/29 23:41:39.861172
*/

//! An entry held while its watches change, and the answer that follows.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, json};
use renar_platform_database::library::{Scope, WatchEvent};
use renar_platform_database::{Account, Entry, Work};

use crate::owned::{held, owned};
use crate::summary::Summary;

const NO_EVENT: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Rewatch event not found");

/// The scope an event belongs to.
pub fn scope_of(event: &WatchEvent) -> Scope {
    match (event.season, event.episode) {
        (Some(season), Some(episode)) => Scope::Episode(season, episode),
        _ => Scope::Whole,
    }
}

/// An entry held for a change of its watches.
pub struct Held {
    pub work: Work,
    pub account: Account,
    pub entry: Entry,
}

impl Held {
    /// The entry of whoever is signed in, locked.
    pub async fn take(call: &Call, id: i64) -> Result<Self, ApiError> {
        let (mut work, account) = call.app.signed_in(&call.asked).await?;
        let entry = owned(&mut work, &account, id).await?;
        let entry = held(&mut work, &account, entry.id).await?;
        Ok(Self {
            work,
            account,
            entry,
        })
    }

    /// The event of this entry that a request names.
    pub async fn event(&mut self, id: i64) -> Result<WatchEvent, ApiError> {
        let found = self.work.watch_event(self.entry.id, id).await?;
        found.ok_or(NO_EVENT)
    }

    /// Commits and tells the owner's open apps.
    pub async fn commit(self, call: &Call) -> Result<i32, ApiError> {
        self.work.commit().await?;
        call.app.events.publish(self.account.id, "library_changed");
        Ok(self.entry.id)
    }

    /// The same for a change that others, such as badges, are worked out from.
    /// `scope` is what was watched: others aren't to see that anything changed for an episode that hasn't aired.
    pub async fn commit_watched(mut self, call: &Call, scope: Scope) -> Result<i32, ApiError> {
        if let Scope::Episode(season, episode) = scope {
            let hide = self.work.hide_change(&self.entry, (season, episode));
            hide.await?;
        }
        let account = self.account.id;
        let id = self.commit(call).await?;
        call.app.watched(account);
        Ok(id)
    }
}

/// The answer with where an entry stands now.
pub async fn summed(call: &Call, id: i32) -> Answer {
    let mut work = call.app.database.begin().await?;
    json(StatusCode::OK, &Summary::of(&mut work, id).await?)
}
