/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:34.627077
+ Revised: 	2026/12/26 00:42:28.911793
*/

//! The admin panel as a browser sees it: who gets in, what each role may open, and what is left
//! behind in the database.

mod accounts;
pub mod browser;
mod gate;
pub mod heard;
mod invites;
mod legal;
mod moderation;
mod phones;
pub mod post;
mod races;
mod releases;
mod reports;
mod roles;
mod sign_in;
mod site;
mod update;
mod usage;

use browser::{Browser, server};
