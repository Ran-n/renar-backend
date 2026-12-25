/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.348314
+ Revised: 	2026/12/25 16:38:35.825359
*/

//! Which edition a reader most likely has, and the order they are listed in.

use std::cmp::Reverse;

use crate::Edition;

/// The one other language a guess is made in. A reader of Galician is far likelier to hold an
/// English copy than the newest Romanian one.
const FALLBACK: &str = "eng";

/// The app's languages in the three letters libraries use.
fn library_code(language: Option<&str>) -> Option<&'static str> {
    Some(match language? {
        "en" => "eng",
        "es" => "spa",
        "gl" => "glg",
        "pt" => "por",
        "eo" => "epo",
        _ => return None,
    })
}

/// Among the editions in the reader's language that say their pages, the newest, which is the one
/// most likely on sale; of two of one year, one with a cover. Else the same in English.
#[must_use]
pub fn guessed_edition<'a>(editions: &'a [Edition], language: Option<&str>) -> Option<&'a Edition> {
    let newest_in = |code: &str| {
        let mut best: Option<&Edition> = None;
        let rank = |one: &Edition| (one.publish_year.unwrap_or(0), one.cover_id.is_some());
        for edition in editions {
            let fits = edition.page_count.is_some() && edition.language.as_deref() == Some(code);
            if fits && best.is_none_or(|best| rank(edition) > rank(best)) {
                best = Some(edition);
            }
        }
        best
    };
    let codes = [library_code(language), Some(FALLBACK)];
    codes.into_iter().flatten().find_map(newest_in)
}

/// The editions in the reader's language first, then the rest, each the newest first.
#[must_use]
pub fn in_order(mut editions: Vec<Edition>, language: &str) -> Vec<Edition> {
    let code = library_code(Some(language));
    editions.sort_by_cached_key(|edition| {
        (
            edition.language.as_deref() != code,
            Reverse(edition.publish_year.unwrap_or(0)),
            edition.edition_id.clone(),
        )
    });
    editions
}
