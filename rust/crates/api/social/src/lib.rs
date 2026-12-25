/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.085733
+ Revised: 	2026/12/25 17:08:53.956562
*/

//! Following, blocking, reviews, comments and their reactions, reports, notifications and the
//! live events that tell an account's open apps of a change.
//!
//! Who may see what: a block hides each of the two from the other, a suspended account is hidden
//! from everyone, and neither is ever told apart from something that isn't there, but for a
//! suspended account's own profile.

mod asking;
mod blocks;
mod comments;
mod events;
mod follows;
mod looks;
mod notifications;
mod reactions;
mod reports;
mod reviews;
mod timelines;
mod users;

use renar_api_shared::Route;

/// The routes of this area, in the order the Python server has them.
#[must_use]
pub fn routes() -> Vec<Route> {
    let groups = [
        reviews::routes(),
        // Before the profiles, whose `/users/{user_id}` would take `/users/blocked`.
        blocks::routes(),
        users::routes(),
        comments::routes(),
        notifications::routes(),
        events::routes(),
    ];
    groups.into_iter().flatten().collect()
}
