/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.808994
+ Revised: 	2026/12/27 18:04:52.855665
*/

//! The statements of this area: what the statistics count and the badges are made of.

mod awards;
mod dues;
mod releases;
mod shelf;
mod style;
mod watching;

pub use awards::{NewBadge, Streak, Tapped};
pub use dues::{Due, Evaluation};
pub use releases::Release;
pub use shelf::OnShelf;
pub use sqlx::types::Json;
pub use style::{Style, VerificationAsk};
pub use watching::{Counted, Place, Watched};
