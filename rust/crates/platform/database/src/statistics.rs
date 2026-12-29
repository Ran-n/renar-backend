/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.808994
+ Revised: 	2026/12/29 17:07:27.473133
*/

//! The statements of this area: what the statistics count and the badges are made of.

mod awards;
mod completions;
mod dues;
mod releases;
mod shelf;
mod style;
mod taken_back;
mod watching;

pub use awards::{HeldBadge, NewBadge, Streak, Viewing};
pub use completions::{Completion, EpisodeCount, ShownEpisode};
pub use dues::{Due, Evaluation, Waiting};
pub use releases::Release;
pub use shelf::OnShelf;
pub use sqlx::types::Json;
pub use style::{Style, VerificationAsk};
pub use taken_back::LevelKey;
pub use watching::{Counted, Place, Watched};
