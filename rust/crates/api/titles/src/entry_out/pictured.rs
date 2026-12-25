/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:31:07.128418
+ Revised: 	2026/12/25 16:38:33.363672
*/

//! The names and pictures of an entry.

use renar_model_titles::{artwork_of_source, title_url};
use renar_platform_database::Entry;
use serde::Serialize;

/// Its title's names and pictures. `poster_url` is the one to show; `custom_poster_url` the
/// owner's own, which only shows while they are premium.
#[derive(Debug, Clone, Serialize)]
pub struct Pictured {
    id: i32,
    media_type: &'static str,
    title: String,
    pub display_title: String,
    original_title: Option<String>,
    year: Option<i32>,
    poster_url: Option<String>,
    custom_poster_url: Option<String>,
    custom_poster_artwork_id: Option<String>,
    backdrop_url: Option<String>,
    custom_backdrop_url: Option<String>,
    custom_backdrop_artwork_id: Option<String>,
}

/// The picture to show, the owner's own, and what that is called among the catalogue's.
fn pictures(
    (hash, source): (Option<&String>, Option<&String>),
    (shared, is_premium): (Option<String>, IsPremium),
) -> (Option<String>, Option<String>, Option<String>) {
    let own = hash.map(|hash| format!("/images/{hash}"));
    let shown = own.clone().filter(|_| is_premium.0).or(shared);
    (
        shown,
        own,
        source.and_then(|source| artwork_of_source(source)),
    )
}

/// Whether the owner's own pictures show.
#[derive(Clone, Copy)]
pub struct IsPremium(pub bool);

/// The names and pictures of an entry.
pub fn pictured(entry: &Entry, is_premium: IsPremium) -> Pictured {
    let title = &entry.title;
    let shared = |stored: &Option<String>, kind| {
        let is_there = stored.as_deref().is_some_and(|stored| !stored.is_empty());
        is_there.then(|| title_url(title.id, kind))
    };
    let poster = pictures(
        (entry.poster_hash.as_ref(), entry.poster_source.as_ref()),
        (shared(&title.poster_url, "poster"), is_premium),
    );
    let backdrop = pictures(
        (entry.backdrop_hash.as_ref(), entry.backdrop_source.as_ref()),
        (shared(&title.backdrop_url, "backdrop"), is_premium),
    );
    Pictured {
        id: entry.id,
        media_type: title.kind.stored(),
        title: title.title.clone(),
        display_title: title.title.clone(),
        original_title: title.original_title.clone(),
        year: title.year,
        poster_url: poster.0,
        custom_poster_url: poster.1,
        custom_poster_artwork_id: poster.2,
        backdrop_url: backdrop.0,
        custom_backdrop_url: backdrop.1,
        custom_backdrop_artwork_id: backdrop.2,
    }
}
