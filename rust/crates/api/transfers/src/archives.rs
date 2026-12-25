/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.717194
+ Revised: 	2026/12/25 19:45:11.694281
*/

//! Archives that strangers upload, read so that a hostile one costs no more than a harmless one.
//!
//! Every limit is checked twice where an archive speaks for itself: on what it says, and on what
//! really comes out. Nothing in an archive ever names a path: a reader is told which names are
//! wanted and which files of the server's own they go to.

pub mod patience;
pub mod seven;
pub mod zipped;

use std::io::{self, Read, Write};

use crate::refusal::{Refusal, disk};
use patience::Patience;

/// How much is copied before the time is looked at again.
const PIECE: usize = 64 * 1024;

/// Copies what an archive has under a name, at most `most` bytes. Gives how many it was.
///
/// # Errors
///
/// When there are more, it is damaged, or it takes too long.
fn copy(
    from: &mut dyn Read,
    to: &mut dyn Write,
    (most, patience): (u64, &Patience),
) -> Result<u64, Refusal> {
    let (mut piece, mut copied) = (vec![0; PIECE], 0_u64);
    loop {
        patience.check()?;
        let read = match from.read(&mut piece) {
            Ok(0) => return Ok(copied),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(patience.blame(&error)),
        };
        copied = copied.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        if copied > most {
            return Err(Refusal::TooLarge);
        }
        to.write_all(&piece[..read])
            .map_err(disk("a file can't be unpacked"))?;
    }
}
