/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.409161
+ Revised: 	2026/12/25 20:36:58.079854
*/

//! The guard at the server's door: who a request comes from, how often it may ask, which paths
//! are bait, and how many wrong passwords a name gets.
//!
//! Everything here is in memory and takes the time as an argument. A restart forgets the counts
//! on purpose: a scanner earns its ban again within seconds. The bans themselves are stored by
//! `renar-platform-database`.

mod bait;
mod budget;
mod client;
mod door;
mod limits;
mod proxy;
mod window;

pub use bait::{ROBOTS_TXT, is_honeypot};
pub use budget::{Budgets, Guess, LONGEST_NAME, Subject};
pub use client::{Origin, forwarded_client, is_address};
pub use door::{Banning, Barred, Door, Pass, Visit};
pub use limits::Limits;
pub use proxy::is_trusted_proxy;
