/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.072417
+ Revised: 	2026/12/27 18:12:53.711129
*/

//! How far someone is in a series or a book.

use renar_model_library::{EpisodeCounts, Status, finished, percent};

#[test]
fn what_is_left_is_what_was_shown_and_not_seen() {
    let left = |status, watched| EpisodeCounts::of(status, 3, watched).left;
    assert_eq!(
        [-1, 0, 1, 3, 9].map(|watched| left(Status::Watching, watched)),
        [Some(3), Some(3), Some(2), Some(0), Some(0)]
    );
    assert_eq!(left(Status::Completed, 0), Some(0));
    assert_eq!(left(Status::Paused, 1), Some(2));
    assert_eq!(EpisodeCounts::of(Status::Watching, 3, 1).aired, Some(3));
    let unknown = EpisodeCounts::default();
    assert_eq!((unknown.aired, unknown.left), (None, None));
}

#[test]
fn a_finished_book_has_all_its_pages_read() {
    assert_eq!(
        [
            finished(10, Some(320)),
            finished(400, Some(320)),
            finished(3, None)
        ],
        [320, 400, 3]
    );
    assert_eq!(
        [
            percent(107, Some(320)),
            percent(400, Some(320)),
            percent(1, None)
        ],
        [Some(33), Some(100), None]
    );
}
