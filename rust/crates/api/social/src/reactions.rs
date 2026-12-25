/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.491229
+ Revised: 	2026/12/25 17:08:54.496468
*/

//! Liking and disliking reviews and comments. Whoever may read one may react to it, their own
//! included.

use axum::http::Method;
use renar_api_shared::{Answer, Call, Route, empty};
use renar_platform_database::social::Reactable;

use crate::asking::{NOT_FOUND, only_number, or_gone};
use crate::{comments, reviews};

/// Which reaction a route sets or takes back.
#[derive(Clone, Copy)]
struct Reaction {
    what: Reactable,
    value: i32,
}

const fn path_name(what: Reactable) -> &'static str {
    match what {
        Reactable::Comment => "comment_id",
        Reactable::Review => "review_id",
    }
}

/// Only a change to a comment is told to the reader's other apps.
fn tell(call: &Call, what: Reactable, user: i32) {
    if what == Reactable::Comment {
        call.app.events.publish(user, comments::CHANGED);
    }
}

async fn react(call: Call, reaction: Reaction) -> Answer {
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let what = reaction.what;
    let id = only_number(&call, path_name(what))?;
    match what {
        Reactable::Comment => comments::reachable(&mut work, reader.id, id).await?,
        Reactable::Review => reviews::reachable(&mut work, reader.id, id).await?,
    };
    let changed = work.react(what, (id, reader.id), reaction.value).await;
    let changed = changed.map_err(or_gone(NOT_FOUND))?;
    work.commit().await?;
    if changed {
        tell(&call, what, reader.id);
    }
    Ok(empty())
}

async fn take_back(call: Call, reaction: Reaction) -> Answer {
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let what = reaction.what;
    let id = only_number(&call, path_name(what))?;
    let changed = work
        .take_reaction_back(what, (id, reader.id), reaction.value)
        .await?;
    work.commit().await?;
    if changed {
        tell(&call, what, reader.id);
    }
    Ok(empty())
}

/// The four routes of one thing's reactions, at its `…/like` and `…/dislike`.
pub fn routes(what: Reactable, (like, dislike): (&'static str, &'static str)) -> Vec<Route> {
    let pair = |path, value| {
        let reaction = Reaction { what, value };
        [
            Route::new(Method::POST, path, move |call| react(call, reaction)),
            Route::new(Method::DELETE, path, move |call| take_back(call, reaction)),
        ]
    };
    pair(like, 1).into_iter().chain(pair(dislike, -1)).collect()
}
