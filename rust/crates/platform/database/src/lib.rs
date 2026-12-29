/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.510601
+ Revised: 	2026/12/29 17:07:26.262169
*/

//! The Postgres database: connections, the schema, and every statement the server runs.
//!
//! Every value reaches a statement as a bound parameter. An error of the database never leaves
//! this crate as it is, because its text can quote a row: see [`Failure`].

mod accounts;
mod address;
mod authenticator_setup;
mod authenticators;
mod bans;
mod confirmation;
mod connect;
mod failure;
mod invites;
pub mod leaks;
pub mod library;
mod notices;
pub mod panel;
mod pictures;
mod profiles;
mod registration;
mod roles;
mod schema;
mod site;
pub mod social;
pub mod statistics;
mod tasks;
mod titles;
pub mod transfers;
pub mod upkeep;
mod usage;
mod widgets;

pub use accounts::Account;
pub use address::ConnectError;
pub use authenticator_setup::Setup;
pub use authenticators::Authenticator;
pub use bans::Strike;
pub use confirmation::{MailLimits, MailedCode, Mailing, NewCode};
pub use connect::{Database, Work};
pub use failure::{Failure, Kind};
pub use invites::{Invite, NewInvite};
pub use library::{Entry, EntrySheet, Moment, NewEntry, Origin, Scope, WatchPlace};
pub use notices::Notice;
pub use pictures::Unhung;
pub use profiles::{OwnPicture, Preferences};
pub use registration::{EMAIL_INDEXES, IDENTITY_INDEXES, NAME_INDEXES, NewAccount};
pub use schema::{BASELINE, History, Migration, Prepared, SCHEMA_LOCK, SchemaError};
pub use site::{Perks, SiteSettings};
pub use tasks::{Outcome, TaskState};
pub use titles::{
    Adopts, CacheSlot, Fill, Identity, Link, Linked, NO_SEASON, NewEpisode, Role, SeasonState,
    Seen, Stored, StoredEdition, StreamingService, Title, TitleSpec,
};
pub use usage::{Calls, Usage};

/// What a statement gives, or why it failed.
pub type Result<T, E = Failure> = std::result::Result<T, E>;
