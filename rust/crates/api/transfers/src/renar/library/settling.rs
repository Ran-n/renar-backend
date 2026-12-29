/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 10:02:07.586208
+ Revised: 	2026/12/29 19:45:26.442063
*/

//! What the watches of a row make of its entry: how many episodes were seen, where its owner is, when
//! they last watched, and the status. It is put right in the transaction that writes them, because
//! nothing says whether an import gets to its end.
//!
//! An entry that an older version left without that is mended when a file names it again.

use renar_model_library::{Status, has_ended};
use renar_platform_database::library::Kept;
use renar_platform_database::{Entry, Work};

use super::{Change, Item};
use crate::progress::{self, Found};
use crate::refusal::Refusal;

/// What is still to be put right of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lacks {
    /// Its count, its place and its status.
    Everything,
    /// Its count and its place: its owner chose the status after an import left it.
    Count,
    /// Only when it was last watched.
    Date,
    Nothing,
}

/// Whether an entry is finished though its series goes on, which the app never leaves so.
fn is_finished_early(entry: &Entry) -> bool {
    entry.status == Status::Completed && !has_ended(entry.title.show_status.as_deref())
}

impl Lacks {
    /// By the entry as it was before its row was written into it.
    fn of((entry, item): (&Entry, &Item), change: &Change) -> Self {
        let added = change.added;
        // An import that was cut off leaves too few. More than are marked is what its owner typed in.
        let is_miscounted =
            i32::try_from(added.marked).is_ok_and(|marked| marked > entry.episodes_watched);
        let is_touched = change.is_new || change.is_filled || added.episodes > 0;
        let has_file_status = is_touched || entry.status == item.status;
        if has_file_status
            && (is_miscounted || is_finished_early(entry) || (is_touched && added.marked > 0))
        {
            Self::Everything
        } else if is_miscounted {
            Self::Count
        } else if added.has_watches() {
            Self::Date
        } else {
            Self::Nothing
        }
    }
}

/// The status an entry begins with. A finished series that goes on is being watched, unless it only
/// waits for its episodes to be marked.
async fn begun(work: &mut Work, entry: &Entry) -> Result<Status, Refusal> {
    if is_finished_early(entry) && work.late_seasons(entry.id).await?.is_none() {
        return Ok(Status::Watching);
    }
    Ok(entry.status)
}

/// Puts an entry right after its row was written. The caller holds it. Whether its count, its place or
/// its status is another now.
pub(super) async fn settle(
    work: &mut Work,
    (before, item): (&Entry, &Item),
    change: &Change,
) -> Result<bool, Refusal> {
    let lacks = Lacks::of((before, item), change);
    match lacks {
        Lacks::Nothing => return Ok(false),
        Lacks::Date => {
            work.restamp_entry(before.id).await?;
            return Ok(false);
        }
        Lacks::Everything | Lacks::Count => {}
    }
    // As it is now: the one in hand is from before it was filled.
    let Some(entry) = work.lock_entry(before.id).await? else {
        return Ok(false);
    };
    if lacks == Lacks::Count {
        return progress::recount(work, &entry).await;
    }
    let kept = Kept {
        status: begun(work, &entry).await?,
        ..Kept::of(&entry)
    };
    progress::settle(work, &entry, (kept, Found::from(change.is_new))).await
}
