/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.510601
+ Revised: 	2026/12/25 15:41:02.173570
*/

//! The Postgres database: connections, the schema, and every statement the server runs.
//!
//! Every value reaches a statement as a bound parameter. An error of the database never leaves
//! this crate as it is, because its text can quote a row: see [`Failure`].

mod accounts;
mod authenticator_setup;
mod authenticators;
mod bans;
mod confirmation;
mod connect;
mod failure;
mod invites;
mod pictures;
mod profiles;
mod registration;
mod roles;
mod schema;
mod site;
mod tasks;
mod usage;
mod widgets;

pub use accounts::Account;
pub use authenticator_setup::Setup;
pub use authenticators::Authenticator;
pub use bans::Strike;
pub use confirmation::{MailedCode, NewCode};
pub use connect::{ConnectError, Database, Work};
pub use failure::{Failure, Kind};
pub use invites::{Invite, NewInvite};
pub use pictures::Unhung;
pub use profiles::{OwnPicture, Preferences};
pub use registration::{EMAIL_INDEXES, IDENTITY_INDEXES, NAME_INDEXES, NewAccount};
pub use schema::{BASELINE, Prepared, SchemaError};
pub use site::{Perks, SiteSettings};
pub use tasks::{Outcome, TaskState};
pub use usage::{Calls, Usage};

/// What a statement gives, or why it failed.
pub type Result<T, E = Failure> = std::result::Result<T, E>;
