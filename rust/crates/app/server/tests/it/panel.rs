/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:34.627077
+ Revised: 	2026/12/25 18:34:04.407368
*/

//! The admin panel as a browser sees it: who gets in, what each role may open, and what is left
//! behind in the database.

mod accounts;
mod browser;
mod gate;
mod moderation;
mod phones;
mod post;
mod reports;
mod roles;
mod sign_in;

use browser::{Browser, server};
