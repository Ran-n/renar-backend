/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.808994
+ Revised: 	2026/12/25 17:24:58.646923
*/

//! The statements of this area: what the statistics count and the badges are made of.

mod awards;
mod releases;
mod shelf;
mod style;
mod watching;

pub use awards::{NewBadge, Streak, Tapped};
pub use releases::Release;
pub use shelf::OnShelf;
pub use sqlx::types::Json;
pub use style::{Style, VerificationAsk};
pub use watching::{Counted, Place, Watched};
