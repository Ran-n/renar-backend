/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:37:45.379442
+ Revised: 	2026/12/25 19:45:11.635496
*/

//! A body handed over piece by piece to whoever takes a form apart.
//!
//! multer keeps all that has arrived, and the start of a part until it is whole, however long that
//! is. A form of hundreds of megabytes would fill the memory either way, so it is given no more
//! than one piece at a time, and nothing once it has kept too much of it to itself.

use std::error::Error;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};

use axum::body::Bytes;
use futures_util::Stream;

/// The most that is given without any of it coming out again.
const MOST_KEPT: usize = 1024 * 1024;

/// What was given since the reader last had something to show for it.
#[derive(Debug, Clone, Default)]
pub struct Kept(Arc<AtomicUsize>);

impl Kept {
    /// The reader has something to show.
    pub fn is_out(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

/// The body.
pub struct Paced<S> {
    body: S,
    kept: Kept,
    has_given: bool,
}

impl<S> Paced<S> {
    /// This body, and what to tell when some of it came out.
    pub fn new(body: S) -> (Self, Kept) {
        let kept = Kept::default();
        let paced = Self {
            body,
            kept: kept.clone(),
            has_given: false,
        };
        (paced, kept)
    }
}

impl<S, E> Stream for Paced<S>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: Into<Box<dyn Error + Send + Sync>>,
{
    type Item = Result<Bytes, Box<dyn Error + Send + Sync>>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.has_given {
            // The reader looks at what it has before it is asked for more.
            self.has_given = false;
            context.waker().wake_by_ref();
            return Poll::Pending;
        }
        let Some(piece) = ready!(Pin::new(&mut self.body).poll_next(context)) else {
            return Poll::Ready(None);
        };
        let piece = piece.map_err(Into::into)?;
        if self.kept.0.fetch_add(piece.len(), Ordering::Relaxed) > MOST_KEPT {
            return Poll::Ready(Some(Err("the start of a part has no end".into())));
        }
        self.has_given = true;
        Poll::Ready(Some(Ok(piece)))
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use axum::body::Bytes;
    use futures_util::{StreamExt, stream};
    use multer::Multipart;

    use super::Paced;

    /// The pieces of a body, each of 64 KB.
    fn body(
        start: &str,
        count: usize,
    ) -> impl futures_util::Stream<Item = Result<Bytes, Infallible>> + Unpin + use<> {
        let filler = std::iter::repeat_n(Bytes::from(vec![b'x'; 64 * 1024]), count);
        let pieces = std::iter::once(Bytes::from(start.to_owned())).chain(filler);
        stream::iter(pieces.map(Ok))
    }

    #[tokio::test]
    async fn a_long_part_comes_out_in_small_pieces() {
        let start = "--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n";
        let (paced, kept) = Paced::new(body(start, 100));
        let mut parts = Multipart::new(paced, "b");
        let mut part = parts.next_field().await.expect("a start").expect("a part");
        let mut read = 0;
        while let Ok(Some(piece)) = part.chunk().await {
            assert!(piece.len() <= 128 * 1024, "{} bytes at once", piece.len());
            read += piece.len();
            kept.is_out();
        }
        assert_eq!(read, 100 * 64 * 1024, "until the end that is missing");
    }

    #[tokio::test]
    async fn a_part_whose_start_has_no_end_is_refused_before_it_fills_the_memory() {
        let (paced, _) = Paced::new(body("--b\r\nContent-Disposition: ", 1_000_000));
        let mut given = 0;
        let counted = paced.inspect(|piece| given += piece.as_ref().map_or(0, Bytes::len));
        let refused = Multipart::new(counted, "b").next_field().await.is_err();
        assert!(refused);
        assert!(given < 2 * 1024 * 1024, "{given} bytes");
    }
}
