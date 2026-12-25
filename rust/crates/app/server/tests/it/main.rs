/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.866179
+ Revised: 	2026/12/25 15:41:01.091113
*/

//! The whole server over real connections: the answers recorded from the Python server
//! (`rust/contract`), and what only this server decides.

mod accounts;
mod closed;
mod contract;
mod running;
mod start;
