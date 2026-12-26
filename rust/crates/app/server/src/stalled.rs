/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.766342
+ Revised: 	2026/12/26 21:46:09.752156
*/

//! Gives up on callers who stop: one who no longer reads the answer, or no longer sends the body
//! that is waited for. A slow one goes on for as long as it takes, and so does a quiet stream of
//! events, where nothing waits.

use std::io::{self, ErrorKind, IoSlice};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, Bytes};
use http_body::{Body as HttpBody, Frame, SizeHint};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::{Sleep, sleep};

use crate::places::Place;

/// How long nothing at all may move: a phone may lose its line for a while.
const LONGEST: Duration = Duration::from_mins(2);

/// How long something has waited, from the first time it had to.
#[derive(Default)]
struct Patience(Option<Pin<Box<Sleep>>>);

impl Patience {
    /// What came of a try, or a failure when the tries have waited too long.
    fn watch<T>(&mut self, context: &mut Context<'_>, tried: Poll<T>) -> Poll<io::Result<T>> {
        if let Poll::Ready(done) = tried {
            self.0 = None;
            return Poll::Ready(Ok(done));
        }
        let end = self.0.get_or_insert_with(|| Box::pin(sleep(LONGEST)));
        ready!(end.as_mut().poll(context));
        Poll::Ready(Err(io::Error::new(ErrorKind::TimedOut, "nothing moved")))
    }
}

/// A connection that ends when what is sent through it is no longer taken. It keeps its place
/// among the open ones.
pub struct Steady<S = TcpStream> {
    caller: S,
    _place: Option<Place>,
    patience: Patience,
}

impl<S> Steady<S> {
    pub(crate) fn new(caller: S, place: impl Into<Option<Place>>) -> Self {
        Self {
            caller,
            _place: place.into(),
            patience: Patience::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn caller(&self) -> &S {
        &self.caller
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Steady<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.caller).poll_read(context, buffer)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Steady<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let tried = Pin::new(&mut self.caller).poll_write(context, bytes);
        self.patience.watch(context, tried).map(Result::flatten)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.caller).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.caller).poll_shutdown(context)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        pieces: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let tried = Pin::new(&mut self.caller).poll_write_vectored(context, pieces);
        self.patience.watch(context, tried).map(Result::flatten)
    }

    fn is_write_vectored(&self) -> bool {
        self.caller.is_write_vectored()
    }
}

/// A request's body that fails when nothing of it comes while somebody waits for it.
pub struct Coming<B> {
    body: B,
    patience: Patience,
}

impl<B> Coming<B> {
    pub(crate) fn new(body: B) -> Self {
        Self {
            body,
            patience: Patience::default(),
        }
    }
}

impl<B> HttpBody for Coming<B>
where
    B: HttpBody<Data = Bytes, Error: Into<axum::BoxError>> + Unpin,
{
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let tried = Pin::new(&mut self.body).poll_frame(context);
        Poll::Ready(match ready!(self.patience.watch(context, tried)) {
            Ok(frame) => frame.map(|frame| frame.map_err(axum::Error::new)),
            Err(stopped) => Some(Err(axum::Error::new(stopped))),
        })
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl<B> From<Coming<B>> for Body
where
    B: HttpBody<Data = Bytes, Error: Into<axum::BoxError>> + Unpin + Send + 'static,
{
    fn from(body: Coming<B>) -> Self {
        Self::new(body)
    }
}
