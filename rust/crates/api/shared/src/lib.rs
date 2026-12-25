/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.882252
+ Revised: 	2026/12/25 14:35:50.882252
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
mod failure;
mod fields;
mod form;
mod headers;
mod json;
mod moment;
mod origin;
mod routes;
mod server;
mod session;
mod site;

pub use answer::{Answer, json, retry_after};
pub use app::{App, Options};
pub use asked::{Asked, Call};
pub use chores::{keep_counts, keep_site_settings, keep_tidy, load_site_settings, write_counts};
pub use failure::{ApiError, BUSY, Problem};
pub use fields::Fields;
pub use form::Form;
pub use moment::{moment, some_moment};
pub use routes::{Route, Routes};
pub use server::Server;
