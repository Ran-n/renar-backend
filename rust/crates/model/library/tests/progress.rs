/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.072417
+ Revised: 	2026/12/25 16:38:35.556541
*/

//! Where someone is in a series or a book.

use renar_model_library::{Episode, Position, finished, percent};

fn episodes() -> Vec<Episode> {
    let episode = |(season, number)| Episode {
        season,
        number,
        name: Some(format!("{season}x{number}")),
    };
    [(0, 1), (1, 1), (1, 2), (2, 1)].map(episode).to_vec()
}

fn told(
    at: (Option<i32>, Option<i32>),
) -> (Option<String>, Option<usize>, Option<String>, Option<usize>) {
    let episodes = episodes();
    let position = Position::among(&episodes, at);
    let name = |episode: Option<&Episode>| episode.and_then(|one| one.name.clone());
    (
        name(position.current),
        position.current_total,
        name(position.next),
        position.next_total,
    )
}

#[test]
fn the_next_episode_follows_the_last_one_seen() {
    let name = |name: &str| Some(name.to_owned());
    assert_eq!(
        told((Some(1), Some(1))),
        (name("1x1"), Some(2), name("1x2"), Some(2))
    );
    assert_eq!(
        told((Some(1), Some(2))),
        (name("1x2"), Some(2), name("2x1"), Some(1))
    );
    assert_eq!(told((Some(2), Some(1))), (name("2x1"), Some(1), None, None));
    assert_eq!(told((None, None)), (None, None, name("0x1"), Some(1)));
    assert_eq!(
        told((Some(1), Some(9))),
        (None, Some(2), name("0x1"), Some(1))
    );
    assert_eq!(Position::among(&[], (Some(1), None)), Position::default());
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
