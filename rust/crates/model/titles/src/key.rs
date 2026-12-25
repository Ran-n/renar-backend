/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.605041
+ Revised: 	2026/12/25 16:38:37.862190
*/

//! What tells titles apart.

use renar_model_auth::{casefold, strip};

use crate::fields::cut;

/// The size of the column.
const LONGEST_KEY: usize = 300;
/// The most digits of an id of Open Library.
const MOST_DIGITS: usize = 16;

/// What a title without a catalogue's number goes by: two such titles with one key are the same.
#[must_use]
pub fn title_key(title: &str) -> String {
    cut(&casefold(strip(title)), LONGEST_KEY)
}

/// What an id of Open Library names. The last letter tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPart {
    /// A book across all its editions: `OL45883W`.
    Work,
    /// An author: `OL34184A`.
    Author,
    /// An edition: `OL7353617M`.
    Edition,
}

/// Whether a text is an id of Open Library of this sort.
#[must_use]
pub fn is_open_library_id(text: &str, part: WorkPart) -> bool {
    let last = match part {
        WorkPart::Work => 'W',
        WorkPart::Author => 'A',
        WorkPart::Edition => 'M',
    };
    let digits = text
        .strip_prefix("OL")
        .and_then(|rest| rest.strip_suffix(last));
    digits.is_some_and(|digits| {
        (1..=MOST_DIGITS).contains(&digits.len())
            && !digits.starts_with('0')
            && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}
