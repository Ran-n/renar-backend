/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.409161
+ Revised: 	2026/12/28 04:43:53.934403
*/

//! The guard at the server's door: who a request comes from, how often it may ask, which paths
//! are bait, and how many wrong passwords a name gets. Callers give an address as it is: what counts
//! by address counts by its [`network_of`] itself.
//!
//! Everything here is in memory and takes the time as an argument. A restart forgets the counts
//! on purpose: a scanner earns its ban again within seconds. The bans themselves are stored by
//! `renar-platform-database`.

mod bait;
mod budget;
mod client;
mod door;
mod limits;
mod network;
mod proxy;
mod window;

pub use bait::{ROBOTS_TXT, is_honeypot};
pub use budget::{Budgets, Guess, Subject, is_nobodys};
pub use client::{Origin, forwarded_client, is_address};
pub use door::{Banning, Barred, Door, Pass, Visit};
pub use limits::Limits;
pub use network::{canonical, network, network_of, typed_address};
pub use proxy::is_trusted_proxy;
