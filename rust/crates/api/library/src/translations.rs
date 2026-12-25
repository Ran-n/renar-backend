/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.840149
+ Revised: 	2026/12/25 17:09:57.840149
*/

//! Titles in the reader's language, as far as the film catalogue's answers are kept here. What
//! isn't is asked for after the answer, so the next one has it.

use std::collections::HashMap;

use renar_api_shared::{ApiError, App, Fields, Text};
use renar_api_titles::{Fetch, Wanted, answer};
use renar_model_titles::{Kind, LANGUAGES};
use renar_platform_database::{Title, Work};

/// How many names one request has fetched: enough for a page, and no more.
const AT_ONCE: usize = 15;

/// The `lang` of a query. None for English, which titles are stored in.
pub fn language(query: &mut Fields) -> Option<String> {
    let rule = Text::any().like("^(en|gl|pt|es|eo)$", |text| LANGUAGES.contains(&text));
    query
        .optional("lang", &rule)
        .filter(|language| language != "en")
}

/// Fetches the names of films and series in a language.
async fn warm(app: App, wanted: Vec<(i32, Kind, i32)>, language: String) {
    for (title, kind, number) in wanted {
        let fetch = Fetch {
            wanted: Wanted::Details,
            language: &language,
            newer_than: None,
        };
        if let Err(trouble) = answer(&app, (kind, number), &fetch).await {
            tracing::warn!("title {title} has no name in {language} yet: {trouble:?}");
        }
    }
}

/// The names that these titles have in a language. Those of the film catalogue without one are
/// fetched after the answer.
pub async fn translated(
    app: &App,
    work: &mut Work,
    (titles, language): (&[&Title], Option<&str>),
) -> Result<HashMap<i32, String>, ApiError> {
    let Some(language) = language.filter(|_| !titles.is_empty()) else {
        return Ok(HashMap::new());
    };
    let ids: Vec<i32> = titles.iter().map(|title| title.id).collect();
    let names: HashMap<i32, String> = work
        .translated_titles(&ids, language)
        .await?
        .into_iter()
        .collect();
    let missing: Vec<(i32, Kind, i32)> = titles
        .iter()
        .filter(|title| !names.contains_key(&title.id))
        .filter_map(|title| Some((title.id, title.kind, title.tmdb_id?)))
        .take(AT_ONCE)
        .collect();
    if !missing.is_empty() {
        app.later(warm(app.clone(), missing, language.to_owned()));
    }
    Ok(names)
}
