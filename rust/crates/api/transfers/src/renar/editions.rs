/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.600316
+ Revised: 	2026/12/25 19:45:12.367897
*/

//! The edition of a book someone reads. Its facts come from the book catalogue, since other
//! readers share them. While that is silent, an edition stored here is used, and another one the
//! reader chose waits on the entry for the daily task that asks again.

use renar_model_titles::{Edition, WorkPart, is_open_library_id};
use renar_outside_open_library::OpenLibraryError;
use renar_platform_database::{Entry, Work};
use serde_json::Value;

use super::Import;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::values::Row;

const PICKED: &str = "picked";
const GUESS: &str = "guess";

/// Gives entries their editions.
#[derive(Debug, Default)]
pub struct Editions {
    is_silent: bool,
}

/// What the catalogue says of an edition.
enum Told {
    /// This.
    Known(Box<Edition>),
    /// That it has none of this id, or that it is another book's.
    Other,
    /// Nothing.
    Silent,
}

/// How the reader chose it. A way nobody knows counts as their own choice: a guess would be
/// replaced.
fn source(row: &Row, dropped: &mut Tally) -> &'static str {
    let given = row.get("edition_source").and_then(Value::as_str);
    let mut known = [GUESS, PICKED, "isbn"].into_iter();
    let found = known.find(|known| Some(*known) == given);
    found.unwrap_or_else(|| {
        dropped.drop_one("editions with an unknown source, kept as picked");
        PICKED
    })
}

impl Editions {
    async fn ask(&mut self, import: &Import<'_>, (edition, work): (&str, &str)) -> Told {
        if self.is_silent {
            return Told::Silent;
        }
        match import.app.catalogues.open_library.edition(edition).await {
            Ok(found) if found.work_id.as_deref() == Some(work) => Told::Known(Box::new(found)),
            Ok(_) | Err(OpenLibraryError::NotFound) => {
                tracing::info!("import: edition {edition} isn't one of work {work}");
                Told::Other
            }
            Err(OpenLibraryError::Unavailable) => {
                tracing::warn!("import: editions not stored here wait for Open Library");
                self.is_silent = true;
                Told::Silent
            }
        }
    }

    /// Gives an entry without an edition the one its row names. Whether it has it now, or waits
    /// for it now.
    pub async fn restore(
        &mut self,
        import: &Import<'_>,
        (entry, row): (&Entry, &Row),
        dropped: &mut Tally,
    ) -> Result<bool, Refusal> {
        let edition = row.get("edition").and_then(|edition| edition.get("ref"));
        let edition = edition
            .and_then(Value::as_str)
            .filter(|id| is_open_library_id(id, WorkPart::Edition));
        let (Some(edition), Some(work_id)) = (edition, &entry.title.work_id) else {
            return Ok(false);
        };
        if entry.edition_id.is_some() {
            return Ok(false);
        }
        let told = self.ask(import, (edition, work_id)).await;
        if matches!(told, Told::Other) {
            return Ok(false);
        }
        let mut work = import.begin().await?;
        // Another request may have chosen one while the catalogue was asked.
        let held = work.lock_entry(entry.id).await?;
        let Some(held) = held.filter(|held| held.edition_id.is_none()) else {
            return Ok(false);
        };
        let source = source(row, dropped);
        let given = give(&mut work, (&held, edition), (told, source)).await?;
        work.commit().await?;
        Ok(given)
    }
}

async fn give(
    work: &mut Work,
    (entry, edition): (&Entry, &str),
    (told, source): (Told, &'static str),
) -> Result<bool, Refusal> {
    if let Told::Known(found) = told {
        let chosen = (entry.title.id, (Some(*found), source));
        work.choose_edition(entry.id, chosen).await?;
        return Ok(true);
    }
    if work
        .give_stored_edition(entry.id, (edition, source))
        .await?
    {
        return Ok(true);
    }
    if source == GUESS || entry.edition_source.is_some() {
        return Ok(false);
    }
    Ok(work.wait_for_edition(entry.id, edition).await?)
}
