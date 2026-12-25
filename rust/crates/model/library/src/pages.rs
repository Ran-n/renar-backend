/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.939316
+ Revised: 	2026/12/25 16:38:35.427323
*/

//! How far someone is in a book.

/// The pages read of a book that was finished: all of them, whatever was counted until then. Who
/// read more than there are keeps that, since pages are counted in different ways.
#[must_use]
pub fn finished(read: i32, total: Option<i32>) -> i32 {
    total.map_or(read, |total| read.max(total))
}

/// The part read, in whole percents and at most 100. None when nobody knows how long the book is.
#[must_use]
pub fn percent(read: i32, total: Option<i32>) -> Option<i64> {
    let total = total.filter(|total| *total != 0)?;
    Some((i64::from(read) * 100 / i64::from(total)).min(100))
}
