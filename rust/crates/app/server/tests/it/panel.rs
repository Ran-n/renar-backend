/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:34.627077
+ Revised: 	2026/12/25 18:17:07.039416
*/

//! The admin panel as a browser sees it: who gets in, what each role may open, and what is left
//! behind in the database.

mod browser;
mod gate;
mod phones;
mod roles;
mod sign_in;

use browser::{Browser, server};
