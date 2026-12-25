/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.510601
+ Revised: 	2026/12/25 14:35:54.510601
*/

//! The Postgres database: connections, the schema, and every statement the server runs.
//!
//! Every value reaches a statement as a bound parameter. An error of the database never leaves
//! this crate as it is, because its text can quote a row: see [`Failure`].

mod accounts;
mod authenticators;
mod bans;
mod connect;
mod failure;
mod schema;
mod site;
mod tasks;
mod usage;

pub use accounts::Account;
pub use authenticators::Authenticator;
pub use bans::Strike;
pub use connect::{ConnectError, Database, Work};
pub use failure::{Failure, Kind};
pub use schema::{BASELINE, Prepared, SchemaError};
pub use site::SiteSettings;
pub use tasks::{Outcome, TaskState};
pub use usage::{Calls, Usage};

/// What a statement gives, or why it failed.
pub type Result<T> = std::result::Result<T, Failure>;
