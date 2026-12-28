/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.410712
+ Revised: 	2026/12/28 04:21:21.878020
*/

//! Writing down what the film catalogue says of a title, and who is in it.

use std::time::Instant;

use renar_api_shared::App;
use renar_model_titles::fields::objects;
use renar_model_titles::{Credited, Facts, Kind, MOST_CAST, credited};
use renar_outside_tmdb::{Payload, TmdbError};
use renar_platform_database::{CacheSlot, Failure, NO_SEASON, Role, Title, Work};

use crate::stored::{Fetch, Wanted, without_credits};
use crate::waiting::in_time;

const DIRECTOR: &str = "Director";

/// Everyone who made a film, as its credits name them.
fn directors(credits: &Payload) -> Vec<Credited> {
    let crew = objects(credits.get("crew"));
    let is_director = |one: &&serde_json::Map<_, _>| {
        one.get("job").and_then(|job| job.as_str()) == Some(DIRECTOR)
    };
    credited(crew.filter(is_director), usize::MAX)
}

/// Sees everybody at once before their roles are written: role by role, two titles with the same people
/// in different ones could block each other.
async fn store_people(
    work: &mut Work,
    title: &Title,
    (details, credits): (&Payload, Option<&Payload>),
) -> Result<(), Failure> {
    let cast = credits.map(|credits| credited(objects(credits.get("cast")), MOST_CAST));
    let makers = match title.kind {
        Kind::Film => credits.map(|credits| (Role::Director, directors(credits))),
        Kind::Series => {
            let creators = credited(objects(details.get("created_by")), usize::MAX);
            Some((Role::Creator, creators))
        }
        Kind::Book => None,
    };
    let cast = cast.map(|cast| (Role::Cast, cast));
    let roles: Vec<(Role, Vec<Credited>)> = cast.into_iter().chain(makers).collect();
    let everyone = roles.iter().flat_map(|(_, people)| people.iter().cloned());
    let mut everyone: Vec<Credited> = everyone.collect();
    everyone.sort_by_key(|one| one.tmdb_id);
    everyone.dedup_by_key(|one| one.tmdb_id);
    work.see_people(&everyone).await?;
    for (role, people) in &roles {
        work.set_people((title.id, *role), people).await?;
    }
    Ok(())
}

/// Keeps details in one language, and the credits that came with them as an answer of their own.
/// The title's own facts and people follow the English ones only.
pub(crate) async fn store_details_in(
    work: &mut Work,
    title: &Title,
    (told, language): (&Payload, &str),
) -> Result<(), Failure> {
    let (details, credits) = without_credits(told);
    let slot = |kind| CacheSlot {
        kind,
        season: NO_SEASON,
        language,
    };
    work.store_answer(title.id, slot("details"), &details)
        .await?;
    if let Some(credits) = &credits {
        work.store_answer(title.id, slot("credits"), credits)
            .await?;
    }
    if language != "en" {
        return Ok(());
    }
    let facts = Facts::read(title.kind, &details);
    work.store_facts(title, &facts).await?;
    store_people(work, title, (&details, credits.as_ref())).await
}

/// Keeps the English details of a film or series, which the caller has locked.
///
/// # Errors
///
/// When the database fails.
pub async fn store_details(work: &mut Work, title: &Title, told: &Payload) -> Result<(), Failure> {
    store_details_in(work, title, (told, "en")).await
}

/// The English details of a film or series named by its number at the catalogue, for a caller that
/// stores them with changes of its own. None when the catalogue gives no answer: whatever the
/// caller does goes on without them. They may be a few hours old, since whoever adds a title was on
/// its page moments ago.
pub async fn current_details(app: &App, title: (Kind, i32)) -> Option<Payload> {
    ask_details(app, title).await.ok()
}

/// The same for a caller with many titles, who has to know why there are none.
///
/// # Errors
///
/// When the catalogue has none, or gives no answer.
pub async fn ask_details(app: &App, (kind, number): (Kind, i32)) -> Result<Payload, TmdbError> {
    let told = Fetch::english(Wanted::Details)
        .ask(app, (kind, number))
        .await;
    told.inspect_err(|error| {
        tracing::warn!("the details of {} {number} wait: {error}", kind.name());
    })
}

/// The same for a request that waits until a moment at most ([`crate::patience_ends`]).
pub async fn details_in_time(
    app: &App,
    (kind, number): (Kind, i32),
    until: Instant,
) -> Option<Payload> {
    let asker = app.clone();
    let question = async move { current_details(&asker, (kind, number)).await };
    let told = in_time(app, until, question).await;
    if told.is_none() {
        tracing::warn!("the details of {} {number} take too long", kind.name());
    }
    told.flatten()
}
