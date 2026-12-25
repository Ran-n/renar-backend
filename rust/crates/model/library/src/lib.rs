/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.874835
+ Revised: 	2026/12/25 16:38:35.364539
*/

//! What someone has in their library: where they are with a title, and what that makes of it.

mod dates;
mod episodes;
mod pages;
mod status;

pub use dates::check_watched_at;
pub use episodes::{Episode, Position};
pub use pages::{finished, percent};
pub use status::{Cause, Standing, Status, UnknownStatus, has_ended};
