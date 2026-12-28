/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.170724
+ Revised: 	2026/12/28 08:29:10.976603
*/

//! The titles that rows name. Everyone shares them, so what is kept of one comes from its
//! catalogue: a file can't write its own idea of a title over what others see.
//!
//! A catalogue is asked before a transaction is begun, never inside one. One that is silent isn't asked
//! about every row: the titles go by what the file says, and the daily tasks fetch the rest.

use renar_api_titles::{ask_details, book_title, store_details};
use renar_model_titles::{Book, Kind};
use renar_outside_tmdb::Payload;
use renar_platform_database::{Title, TitleSpec, Work};

use super::refs::TitleRef;
use super::{Import, books};
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::values::{Row, title_name, year};

/// A title with what its catalogue says of it, ready to be stored.
pub struct Prepared {
    pub spec: TitleSpec,
    book: Option<Book>,
    details: Option<Payload>,
}

impl Prepared {
    pub const fn book(spec: TitleSpec, book: Option<Book>) -> Self {
        Self {
            spec,
            book,
            details: None,
        }
    }

    /// The title, found or made, and locked until the transaction ends: the cleanup of titles
    /// nobody uses leaves it alone until the row that names it is written.
    pub async fn title(&self, work: &mut Work) -> Result<Title, Refusal> {
        if self.spec.kind == Kind::Book {
            return Ok(book_title(work, (&self.spec, self.book.as_ref())).await?);
        }
        let title = work.find_or_create_title(&self.spec).await?;
        let Some(details) = &self.details else {
            return Ok(title);
        };
        store_details(work, &title, details).await?;
        Ok(work.title(title.id).await?.unwrap_or(title))
    }
}

impl Import<'_> {
    /// A film or series, with its details the first time this import names it, if its catalogue tells
    /// them.
    pub async fn screen_title(&mut self, spec: TitleSpec) -> Prepared {
        let number = spec.tmdb_id.map(|number| (spec.kind, number));
        let number = number.filter(|number| self.asked.insert(*number));
        let details = match number.filter(|_| !self.films.is_lasting()) {
            Some(number) => {
                let told = ask_details(self.app, number).await;
                self.films.note(&told);
                told.ok()
            }
            None => None,
        };
        Prepared {
            spec,
            book: None,
            details,
        }
    }

    /// The title a row names. None when it has no name or is of no known kind.
    pub async fn named_title(
        &mut self,
        row: &Row,
        dropped: &mut Tally,
    ) -> Result<Option<Prepared>, Refusal> {
        let (named, name) = (TitleRef::of(row), title_name(row.get("title")));
        let Some(named) = named.filter(|_| !name.is_empty()) else {
            return Ok(None);
        };
        self.title_of((row, &named, name), dropped).await
    }

    /// The title of a row whose reference and name were read. None for a book that is gone from
    /// its catalogue and has no name to go by.
    pub async fn title_of(
        &mut self,
        (row, named, name): (&Row, &TitleRef, String),
        dropped: &mut Tally,
    ) -> Result<Option<Prepared>, Refusal> {
        if named.kind == Kind::Book {
            let spec = books::spec((row, named, name), dropped);
            return books::prepare((self.app, &self.books), spec, dropped).await;
        }
        let spec = TitleSpec {
            kind: named.kind,
            tmdb_id: named.tmdb_id,
            // One number only: that both are one series' is for the catalogue to say.
            tvdb_id: named.tvdb_id.filter(|_| named.tmdb_id.is_none()),
            title: name,
            year: year(row.get("year")),
            ..TitleSpec::default()
        };
        Ok(Some(self.screen_title(spec).await))
    }
}
