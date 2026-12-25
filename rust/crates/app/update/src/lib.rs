/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.102523
+ Revised: 	2026/12/26 00:47:28.306876
*/

//! `renar-server update`: replaces the installed program with the newest release, and puts
//! everything back when that fails.
//!
//! It runs apart from the server, with rights the server doesn't have, and trusts nothing the
//! server could have written: what to install, and whether it may be, it finds out by itself. The
//! order of the steps is in [`engine`], where everything lies in [`Places`], and what is done to
//! the computer besides its files in [`Machine`]. Why it is made this way is in
//! `docs/design-decisions.md`.

mod commands;
mod engine;
mod host;
mod journal;
mod machine;
mod places;
mod postgres;
mod report;

pub use engine::Updater;
pub use host::{Control, Host, PATIENCE};
pub use journal::Journal;
pub use machine::{Done, Machine, Needs, Trouble};
pub use places::{NotBegun, Places};
pub use postgres::{NotAnAddress, Postgres};
