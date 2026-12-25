/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.764423
+ Revised: 	2026/12/25 18:17:07.550735
*/

//! Values made by the Python server's own code (`contract/vectors`), accepted and made again here.

mod names;
mod panel;
mod secrets;
mod tokens;

use serde::de::DeserializeOwned;

/// One of the recorded files.
fn vectors<T: DeserializeOwned>(text: &str) -> T {
    serde_json::from_str(text).expect("a recorded file")
}
