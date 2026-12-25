/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.882252
+ Revised: 	2026/12/25 15:41:00.530380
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
mod client;
mod cors;
mod counter;
mod door;
mod events;
mod failure;
mod fields;
mod form;
mod headers;
mod json;
mod moment;
mod origin;
mod outside;
mod pictures;
mod routes;
mod rules;
mod server;
mod session;
mod site;
mod unread;

pub use answer::{Answer, bare, empty, json, not_kept, page, plain, retry_after};
pub use app::{App, Options};
pub use asked::{Asked, Call};
pub use chores::{keep_counts, keep_site_settings, keep_tidy, load_site_settings, write_counts};
pub use events::Events;
pub use failure::{ApiError, BUSY, Problem};
pub use fields::{Fields, Given, Nested};
pub use json::Sent;
pub use moment::{moment, some_moment};
pub use outside::Outside;
pub use pictures::{Upload, aside};
pub use routes::{Route, Routes};
pub use rules::{
    Choice, Day, Email, Flag, List, Number, Rule, Text, Whole, Written, WrittenMoment,
};
pub use server::Server;
