/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.882252
+ Revised: 	2026/12/28 06:30:07.090192
*/

//! What every route shares: how a request is read, how it is refused, and what happens to it
//! before and after its route.
//!
//! The answers are those of the Python server (`FastAPI`), down to the wording of a validation
//! error, because the apps people have installed read them.

mod access;
mod answer;
mod app;
mod asked;
mod body_limit;
mod chores;
mod chosen;
mod client;
mod clock;
mod cors;
mod counter;
mod door;
mod events;
mod failure;
mod fields;
mod files;
mod form;
mod form_file;
mod gate;
mod headers;
mod json;
mod moment;
mod origin;
mod outside;
mod paced;
mod paging;
mod panel;
mod pictures;
mod places;
mod routes;
mod rules;
mod server;
mod session;
mod sharing;
mod site;
mod unread;
mod watched;
mod web_page;

pub use answer::{Answer, bare, empty, json, not_kept, page, plain, retry_after, see_other};
pub use app::{App, Options};
pub use asked::{Asked, Call};
pub use body_limit::{FILES, MaySend};
pub use chores::{keep_counts, keep_site_settings, keep_tidy, load_site_settings, write_counts};
pub use chosen::{ChosenTask, keep_chosen_tasks, load_chosen_tasks};
pub use events::{Events, Listening};
pub use failure::{ApiError, BUSY, Problem};
pub use fields::{Fields, Given, Nested};
pub use files::{file_answer, file_body};
pub use form_file::{Place, Taken};
pub use json::Sent;
pub use moment::{moment, some_moment};
pub use outside::{Catalogues, Outside};
pub use paging::Page;
pub use pictures::{Swept, Upload, aside};
pub use routes::{Route, Routes};
pub use rules::{
    Choice, Day, Email, Flag, List, Number, Rule, Text, Whole, Written, WrittenMoment,
};
pub use server::Server;
pub use sharing::{GaveWay, join_ahead, keep_shared_out, patiently, recount_some, share_out};
pub use watched::WatchListener;
pub use web_page::{escaped, filled};
