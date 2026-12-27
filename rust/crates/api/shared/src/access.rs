/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.673536
+ Revised: 	2026/12/27 21:29:38.126029
*/

//! The log's line for every request, as the Python server's web server writes it.

use axum::http::StatusCode;

use crate::Asked;
use crate::routes::quoted;

/// Writes it. The logging crate leaves out the tokens, names, addresses and searches that some
/// queries carry.
pub(crate) fn log(asked: &Asked, status: StatusCode) {
    let query = asked
        .query
        .as_ref()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let (peer, port, method, path) = (&asked.peer, asked.port, &asked.method, quoted(&asked.path));
    let status = status.as_u16();
    tracing::info!(target: "access", "{peer}:{port} - \"{method} {path}{query} HTTP/1.1\" {status}");
}
