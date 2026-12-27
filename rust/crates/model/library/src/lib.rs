/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.874835
+ Revised: 	2026/12/27 18:12:53.682025
*/

//! What someone has in their library: where they are with a title, and what that makes of it.

mod dates;
mod episodes;
mod iso;
mod pages;
mod quoted;
mod status;

pub use dates::check_watched_at;
pub use episodes::{Episode, EpisodeCounts};
pub use iso::iso_date;
pub use pages::{finished, percent};
pub use quoted::quoted;
pub use status::{Cause, Standing, Status, UnknownStatus, has_ended};
