/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.807156
+ Revised: 	2026/12/25 20:36:57.012128
*/

//! Speaking HTTP with one caller.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulConnection;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::stalled::Coming;

/// How long the head of a request may take, and how long a caller may stay between two of them.
const HEAD: Duration = Duration::from_secs(30);
/// The most of a head, or of an answer on its way, that is in memory.
const BUFFER: usize = 128 * 1024;

/// Answers the requests that come through a connection, one after the other, until it ends.
pub fn talk<S, A, F>(caller: S, answer: A) -> impl GracefulConnection<Error = hyper::Error> + Send
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: Fn(Request) -> F + Send + 'static,
    F: Future<Output = Response> + Send + 'static,
{
    let service = service_fn(move |request: Request<Incoming>| {
        let answered = answer(request.map(|body| Body::from(Coming::new(body))));
        async { Ok::<_, Infallible>(answered.await) }
    });
    http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEAD)
        .max_buf_size(BUFFER)
        .serve_connection(TokioIo::new(caller), service)
}

#[cfg(test)]
mod tests;
