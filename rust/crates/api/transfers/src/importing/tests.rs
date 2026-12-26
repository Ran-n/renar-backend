/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:26:02.421804
+ Revised: 	2026/12/26 01:26:02.421804
*/

//! How long an upload may take to come in, on a clock that doesn't wait.

use std::future::pending;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use renar_api_shared::{ApiError, FILES};
use tokio::fs::File;
use tokio::time::{Instant, sleep};

use super::in_time;
use crate::limits::MOST_COMING_IN;
use crate::room::Room;
use crate::scratch::Scratch;

#[tokio::test(start_paused = true)]
async fn the_largest_file_gets_through_a_line_of_one_megabit() {
    let seconds = u64::try_from(FILES * 8 / 1_000_000).expect("a number");
    let coming = async {
        sleep(Duration::from_secs(seconds + 1)).await;
        Ok(())
    };
    assert!(in_time(coming).await.is_ok());
}

/// An upload that takes all the room there is and never ends.
async fn endless(media: &Path, room: &Arc<Room>) -> Result<(), ApiError> {
    let scratch = Scratch::new(media).expect("a folder");
    let file = File::create(scratch.file("upload")).await.expect("a file");
    let held = room.take(MOST_COMING_IN).expect("room");
    pending::<()>().await;
    drop((held, file, scratch));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn an_upload_that_never_ends_gives_back_all_it_held() {
    let media = std::env::temp_dir().join(format!("renar-endless-{}", std::process::id()));
    let (room, began) = (Room::of(MOST_COMING_IN), Instant::now());
    let came = in_time(endless(&media, &room)).await;
    let Err(ApiError::Refused(status, _)) = came else {
        panic!("it is let go");
    };
    assert_eq!(status, 408);
    assert!(began.elapsed() <= Duration::from_mins(31));
    assert!(room.take(MOST_COMING_IN).is_some());
    let left = std::fs::read_dir(media.join("transfers")).expect("the folder of them all");
    assert_eq!(left.count(), 0);
    std::fs::remove_dir_all(&media).expect("it goes");
}
