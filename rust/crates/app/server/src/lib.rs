/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.523258
+ Revised: 	2026/12/25 20:36:56.622196
*/

//! Renar's server: puts the parts together, starts them and stops them.

mod https;
mod places;
mod port;
mod run;
mod stalled;
mod start;
mod talk;

pub use https::{Certificate, CertificateError, Guarded};
pub use port::Port;
pub use run::{listen, routes, serve};
pub use start::{StartError, for_a_command, prepare, prepare_with};

/// The version of the Python server this one stands in for, which clients are told.
#[must_use]
pub fn version() -> &'static str {
    const PROJECT: &str = include_str!("../../../../../pyproject.toml");
    let line = PROJECT
        .lines()
        .find_map(|line| line.strip_prefix("version = \""));
    line.and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or("unknown")
}
