/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.719620
+ Revised: 	2026/12/25 16:38:28.862114
*/

//! Who made a film or series and who plays in it.

use std::collections::HashMap;

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, json};
use renar_api_titles::{Fetch, Wanted, answer};
use renar_model_titles::{Kind, credited, person_url};
use renar_platform_database::Work;
use serde::Serialize;

use crate::asking::{asker, number, screen};
use crate::read::{self, Entry, Read};

const DIRECTOR: &str = "Director";

/// A person. The order of the fields is part of the contract, here and below.
#[derive(Debug, Serialize)]
pub struct PersonOut {
    id: i32,
    name: String,
    profile_url: Option<String>,
}

/// Someone who plays in it.
#[derive(Debug, Serialize)]
pub struct CastOut {
    #[serde(flatten)]
    person: PersonOut,
    character: String,
}

/// Someone behind it; `character` is their job.
#[derive(Debug, Serialize)]
struct CrewOut {
    #[serde(flatten)]
    person: PersonOut,
    character: String,
    department: String,
}

#[derive(Debug, Serialize)]
struct CreditsOut {
    cast: Vec<CastOut>,
    crew: Vec<CrewOut>,
    directors: Vec<PersonOut>,
    director_role: &'static str,
}

/// The numbers of people here, by the catalogue's.
pub struct People(HashMap<i32, i32>);

impl People {
    /// Gives everyone in these entries a number.
    pub async fn see<'a>(
        work: &mut Work,
        entries: impl IntoIterator<Item = &'a Entry>,
    ) -> Result<Self, ApiError> {
        let people = credited(entries, usize::MAX);
        Ok(Self(work.see_people(&people).await?))
    }

    /// The person of an entry; none when it has no usable number.
    fn person(&self, entry: &Entry) -> Read<Option<PersonOut>> {
        let name = read::required_text(entry, "name")?;
        let known = entry.get("id").and_then(serde_json::Value::as_i64);
        let known = known.and_then(|id| i32::try_from(id).ok());
        let Some(id) = known.and_then(|id| self.0.get(&id).copied()) else {
            return Ok(None);
        };
        let has_photo = read::filled(entry, "profile_path").is_some();
        Ok(Some(PersonOut {
            id,
            name,
            profile_url: has_photo.then(|| person_url(id)),
        }))
    }

    /// These entries as the cast.
    pub fn cast(&self, entries: &[&Entry]) -> Read<Vec<CastOut>> {
        let one = |entry: &&Entry| {
            let character = read::text(entry, "character")?.unwrap_or_default();
            let person = self.person(entry)?;
            Ok(person.map(|person| CastOut {
                person,
                character: character.to_owned(),
            }))
        };
        entries
            .iter()
            .map(one)
            .filter_map(Result::transpose)
            .collect()
    }

    fn crew(&self, entries: &[&Entry]) -> Read<Vec<CrewOut>> {
        let one = |entry: &&Entry| {
            let job = read::text(entry, "job")?.unwrap_or_default();
            let department = read::text(entry, "department")?.unwrap_or_default();
            let person = self.person(entry)?;
            Ok(person.map(|person| CrewOut {
                person,
                character: job.to_owned(),
                department: department.to_owned(),
            }))
        };
        entries
            .iter()
            .map(one)
            .filter_map(Result::transpose)
            .collect()
    }

    fn persons(&self, entries: &[&Entry]) -> Read<Vec<PersonOut>> {
        let persons = entries.iter().map(|entry| self.person(entry));
        persons.filter_map(Result::transpose).collect()
    }
}

/// The details of a series, whose creators stand where a film has its directors.
async fn creators_of(app: &App, title: (Kind, i32)) -> Result<Option<Entry>, ApiError> {
    if title.0 == Kind::Film {
        return Ok(None);
    }
    let details = answer(app, title, &Fetch::english(Wanted::Details)).await?;
    Ok(Some(details.as_ref().clone()))
}

/// `GET /catalog/{title_id}/credits`
pub async fn credits(call: Call) -> Answer {
    asker(&call).await?;
    let mut path = call.path();
    let id = number(&mut path, "title_id", 1);
    path.finish()?;
    let app = &call.app;
    let (title, number) = screen(app, (id, "A book has no credits")).await?;
    let title = (title.kind, number);
    let told = answer(app, title, &Fetch::english(Wanted::Credits)).await?;
    let details = creators_of(app, title).await?;
    let cast = read::entries(&told, ("cast", usize::MAX))?;
    let crew = read::entries(&told, ("crew", usize::MAX))?;
    let is_director = |one: &&Entry| one.get("job").and_then(|job| job.as_str()) == Some(DIRECTOR);
    let (directing, crew): (Vec<&Entry>, Vec<&Entry>) = crew.into_iter().partition(is_director);
    let (directors, director_role) = match &details {
        Some(details) => (
            read::entries(details, ("created_by", usize::MAX))?,
            "Created by",
        ),
        None => (directing, "Directed by"),
    };
    let mut work = app.database.begin().await?;
    let named = cast.iter().chain(&crew).chain(&directors).copied();
    let people = People::see(&mut work, named).await?;
    let credits = CreditsOut {
        cast: people.cast(&cast)?,
        crew: people.crew(&crew)?,
        directors: people.persons(&directors)?,
        director_role,
    };
    work.commit().await?;
    json(StatusCode::OK, &credits)
}
