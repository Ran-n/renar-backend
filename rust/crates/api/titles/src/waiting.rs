/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 23:32:35.061078
+ Revised: 	2026/12/27 23:32:35.061078
*/

//! How long an answer waits for a catalogue. What a request asks of one goes by the same moment, so
//! two questions after each other don't add their waits up.

use std::time::{Duration, Instant};

use renar_api_shared::App;

/// What whoever asked is made to wait for a catalogue at most.
const PATIENCE: Duration = Duration::from_secs(3);

/// When a request that begins now has waited enough.
#[must_use]
pub fn patience_ends() -> Instant {
    Instant::now() + PATIENCE
}

/// What comes of a question, if it comes in time. Else it goes on by itself, so what it stores or
/// remembers is there for the next one.
pub(crate) async fn in_time<T: Send + 'static>(
    app: &App,
    until: Instant,
    question: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    let answer = tokio::time::timeout_at(until.into(), app.to_the_end(question));
    answer.await.ok()
}
