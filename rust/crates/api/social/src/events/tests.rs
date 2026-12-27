/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:06.383453
+ Revised: 	2026/12/27 18:12:52.984926
*/

//! The stream's pace and end, on a clock that jumps.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use axum::body::Body;
use http_body_util::BodyExt;
use renar_api_shared::Events;
use tokio::time::Instant;

use super::{HEARTBEAT, PACE, Session, body};

const USER: i32 = 1;

/// A session that holds until told otherwise, and counts how often it is asked.
#[derive(Clone, Default)]
struct Held {
    is_over: Arc<AtomicBool>,
    asked: Arc<AtomicU32>,
}

impl Session for Held {
    async fn holds(&self) -> bool {
        self.asked.fetch_add(1, Ordering::Relaxed);
        !self.is_over.load(Ordering::Relaxed)
    }
}

fn opened(session: &Held) -> (Events, Body) {
    let events = Events::default();
    let told = events.listen(USER, 1).expect("a place");
    (events, body(told, session.clone(), PACE))
}

async fn piece(stream: &mut Body) -> Option<String> {
    let frame = stream.frame().await?.expect("no failure");
    let data = frame.into_data().expect("data");
    Some(String::from_utf8(data.to_vec()).expect("a text"))
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_beats_and_an_event_comes_at_once() {
    let session = Held::default();
    let (events, mut stream) = opened(&session);
    let start = Instant::now();
    assert_eq!(piece(&mut stream).await.as_deref(), Some(HEARTBEAT));
    assert_eq!(start.elapsed(), Duration::from_secs(25));
    events.publish(USER, "comment_changed");
    let told = piece(&mut stream).await;
    assert_eq!(
        told.as_deref(),
        Some("event: comment_changed\ndata: {}\n\n")
    );
    assert_eq!(start.elapsed(), Duration::from_secs(25));
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_ends_once_its_session_does() {
    let session = Held::default();
    let (_events, mut stream) = opened(&session);
    let start = Instant::now();
    session.is_over.store(true, Ordering::Relaxed);
    let mut beats = 0;
    while let Some(beat) = piece(&mut stream).await {
        assert_eq!(beat, HEARTBEAT);
        beats += 1;
    }
    assert_eq!((beats, session.asked.load(Ordering::Relaxed)), (12, 1));
    assert_eq!(start.elapsed(), Duration::from_mins(5));
}

#[tokio::test(start_paused = true)]
async fn a_stream_busy_with_events_ends_once_its_session_does() {
    let session = Held::default();
    let (events, mut stream) = opened(&session);
    let start = Instant::now();
    session.is_over.store(true, Ordering::Relaxed);
    let mut heard = 0;
    loop {
        // One every second: no wait ever lasts until a heartbeat.
        tokio::time::sleep(Duration::from_secs(1)).await;
        events.publish(USER, "library_changed");
        if piece(&mut stream).await.is_none() {
            break;
        }
        heard += 1;
    }
    assert_eq!(heard, 299);
    assert_eq!(start.elapsed(), Duration::from_mins(5));
    assert!(events.listen(USER, 1).is_some(), "its place is free again");
}

#[tokio::test(start_paused = true)]
async fn a_session_that_holds_is_asked_every_five_minutes() {
    let session = Held::default();
    let (_events, mut stream) = opened(&session);
    for _ in 0..25 {
        assert_eq!(piece(&mut stream).await.as_deref(), Some(HEARTBEAT));
    }
    assert_eq!(session.asked.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn a_stream_dropped_unread_stops_listening() {
    let (events, stream) = opened(&Held::default());
    assert!(events.listen(USER, 1).is_none());
    drop(stream);
    assert!(events.listen(USER, 1).is_some());
}
