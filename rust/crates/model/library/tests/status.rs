/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.156882
+ Revised: 	2026/12/28 08:29:12.225387
*/

//! What seeing episodes makes of a status.

use renar_model_library::{Cause, Standing, Status, has_ended};

fn standing(status: Status, (watched, total): (i32, i32)) -> Standing {
    Standing {
        status,
        watched,
        specials: 0,
        unlisted: 0,
        total: Some(total),
        is_airing: false,
    }
}

#[test]
fn an_ended_series_is_finished_and_one_that_goes_on_never_is() {
    let seen = standing(Status::Watching, (10, 10));
    assert_eq!(seen.settled(Cause::Marking), Status::Completed);
    let airing = |status| Standing {
        is_airing: true,
        ..standing(status, (10, 10))
    };
    assert_eq!(
        airing(Status::Completed).settled(Cause::Marking),
        Status::Watching
    );
    assert_eq!(
        airing(Status::Paused).settled(Cause::Marking),
        Status::Paused
    );
    let with_specials = Standing {
        specials: 1,
        ..seen
    };
    assert_eq!(with_specials.settled(Cause::Marking), Status::Watching);
}

#[test]
fn an_episode_that_isnt_listed_finishes_nothing_and_opens_nothing_again() {
    let seen = |status| Standing {
        unlisted: 1,
        ..standing(status, (10, 10))
    };
    for cause in [Cause::Catalogue, Cause::Marking] {
        let of = |status| seen(status).settled(cause);
        assert_eq!(of(Status::Watching), Status::Watching);
        assert_eq!(of(Status::Completed), Status::Completed);
    }
    // Taking the mark off a listed one leaves nine of ten.
    let opened = seen(Status::Completed).settled(Cause::Unmarking);
    assert_eq!(opened, Status::Watching);
}

#[test]
fn unmarking_an_episode_opens_a_finished_series_again() {
    let some = standing(Status::Completed, (9, 10));
    assert_eq!(some.settled(Cause::Unmarking), Status::Watching);
    let none = standing(Status::Completed, (0, 10));
    assert_eq!(none.settled(Cause::Unmarking), Status::WantToWatch);
    assert_eq!(none.settled(Cause::Catalogue), Status::Completed);
    let airing = Standing {
        is_airing: true,
        ..none
    };
    assert_eq!(airing.settled(Cause::Catalogue), Status::Watching);
}

#[test]
fn without_a_total_only_a_beginning_shows() {
    let of = |status, watched| Standing {
        total: None,
        ..standing(status, (watched, 0))
    };
    assert_eq!(
        of(Status::Completed, 0).settled(Cause::Marking),
        Status::Completed
    );
    assert_eq!(
        of(Status::WantToWatch, 1).settled(Cause::Marking),
        Status::Watching
    );
    assert_eq!(
        of(Status::Dropped, 1).settled(Cause::Marking),
        Status::Dropped
    );
}

#[test]
fn a_series_nobody_knows_the_end_of_counts_as_over() {
    assert!(has_ended(None) && has_ended(Some("Ended")) && has_ended(Some("Canceled")));
    assert!(!has_ended(Some("Returning Series")));
}
