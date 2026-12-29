/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.690857
+ Revised: 	2026/12/29 17:07:25.780072
*/

//! What the server does without being asked: the periodic tasks, each of which an operator can
//! turn off or give another interval. And the commands for the server's own machine
//! ([`commands`]).
//!
//! A task reads the numbers of what it has to do and then takes one thing at a time, in a
//! transaction of its own, so a run needs little memory and never holds rows for long.

mod accounts;
mod books;
pub mod commands;
mod exports;
mod films;
mod lasting;
mod leaks;
mod links;
mod refresh;
mod run;
mod series;
mod unending;
mod unmatched;

pub use run::{Task, tasks};
pub use unending::unending;
