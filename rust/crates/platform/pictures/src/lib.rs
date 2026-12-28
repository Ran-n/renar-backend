/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.677925
+ Revised: 	2026/12/28 06:30:08.600332
*/

//! Pictures: the folder they are kept in, and what an uploaded one is made into.

mod listing;
mod normal;
mod store;

pub use listing::Listing;
pub use normal::{AVATAR, BACKDROP, BACKGROUND, Crop, Fit, POSTER, PictureError, normal_jpeg};
pub use store::{Pictures, hash_of};
