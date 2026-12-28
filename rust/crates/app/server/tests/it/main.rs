/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.866179
+ Revised: 	2026/12/28 04:43:53.198794
*/

//! The whole server over real connections: the answers recorded from the Python server
//! (`rust/contract`), and what only this server decides.

mod accounts;
mod around;
mod catalogue;
mod closed;
mod codes;
mod contract;
mod held;
mod identity;
mod inside;
mod library;
mod long_bodies;
mod origins;
mod own;
mod panel;
mod running;
mod sessions;
mod social;
mod start;
mod statistics;
mod test_keys;
mod transfers;
mod upkeep;
