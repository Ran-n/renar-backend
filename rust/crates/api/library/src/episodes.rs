/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.311307
+ Revised: 	2026/12/25 17:42:52.829025
*/

//! The episodes of a series in a library: which were watched, and marking them.

mod change;
mod listing;
mod marking;

pub use listing::list;
pub use marking::{bulk, set};
