/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.648450
+ Revised: 	2026/12/28 08:29:09.586540
*/

//! What several areas do with titles and the catalogues that know them: an answer of the film
//! catalogue kept in the database, a title's details and episodes brought up to date, the book a
//! work is, the pictures of both, and the services people watch at. No routes: those that show the
//! catalogue are in `api/catalogue`.
//!
//! A catalogue takes its time to answer. So nothing here asks one while it holds a connection of
//! the database: it reads, lets go, asks, and writes in a transaction of its own.

mod books;
mod details;
mod edition_out;
mod editions;
mod entry_out;
mod links;
mod matching;
mod named;
mod pictures;
mod seasons;
mod services;
mod stored;
mod translations;
mod trouble;
mod waiting;

pub use books::{ask_book, book_title, read_book, spec_of_book};
pub use details::{ask_details, current_details, details_in_time, store_details};
pub use edition_out::EditionOut;
pub use editions::{Chosen, edition_of_work, usual_edition};
pub use entry_out::{EntryOut, pages_total};
pub use links::{NEW_AT_ONCE, are_stale, refresh_links};
pub use matching::{Match, film_named, series_named, series_of_tvdb};
pub use named::{NamedTitle, hold_title};
pub use pictures::{Picture, SIZES, download_artwork, insist_on_artwork};
pub use seasons::{
    Synced, ensure_seasons, sync_announced_seasons, sync_for_an_answer, sync_seasons, sync_series,
    try_lent_again,
};
pub use services::{Service, services, store_service};
pub use stored::{Fetch, Wanted, answer, is_kept, locale};
pub use translations::{language, translated};
pub use trouble::Trouble;
pub use waiting::patience_ends;
