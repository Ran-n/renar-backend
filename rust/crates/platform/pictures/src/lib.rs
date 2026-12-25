/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.677925
+ Revised: 	2026/12/25 15:41:06.361933
*/

//! Pictures: the folder they are kept in, and what an uploaded one is made into.

mod normal;
mod store;

pub use normal::{AVATAR, BACKDROP, BACKGROUND, Crop, Fit, POSTER, PictureError, normal_jpeg};
pub use store::{Pictures, hash_of};
