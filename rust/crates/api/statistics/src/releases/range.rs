/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.359941
+ Revised: 	2026/12/25 17:24:59.311308
*/

//! The `Range` header, read as the Python server's file responses read it. The app resumes a
//! download that broke off with it.

/// Past this many ranges the header is passed over.
const MOST_RANGES: usize = 100;
const MALFORMED: &str = "Malformed range header.";

/// What part of a file is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// All of it.
    Whole,
    /// From `start` up to but not `end`.
    Part { start: u64, end: u64 },
}

/// Why a header can't be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unusable {
    /// It says nothing that can be read: the words to answer with.
    Malformed(&'static str),
    /// It starts past the end.
    Beyond,
}

fn number(text: &str) -> Option<i128> {
    text.parse().ok()
}

/// One `start-end`, both ends included, either left out; `None` for what is no range.
fn range(part: &str, size: i128) -> Option<(i128, i128)> {
    let (start, end) = part.trim().split_once('-')?;
    let (start, end) = (start.trim(), end.trim());
    let first = if start.is_empty() {
        size.saturating_sub(number(end)?).max(0)
    } else {
        number(start)?
    };
    let after = match (start.is_empty(), end.is_empty()) {
        (false, false) => number(end).map(|last| if last < size { last + 1 } else { size })?,
        _ => size,
    };
    Some((first, after))
}

/// The ranges of a header as pairs, overlapping ones joined.
fn ranges(listed: &str, size: i128) -> Result<Vec<(i128, i128)>, Unusable> {
    let mut ranges: Vec<_> = listed
        .split(',')
        .filter_map(|part| range(part, size))
        .collect();
    if ranges.is_empty() {
        return Err(Unusable::Malformed("Range header: range must be requested"));
    }
    if ranges.iter().any(|(start, _)| !(0..size).contains(start)) {
        return Err(Unusable::Beyond);
    }
    if ranges.iter().any(|(start, end)| start >= end) {
        let words = "Range header: start must be less than end";
        return Err(Unusable::Malformed(words));
    }
    ranges.sort_unstable();
    let mut joined: Vec<(i128, i128)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    Ok(joined)
}

/// Reads the header for a file of `size` bytes. Several ranges that don't join are answered with
/// the whole file: no app asks for them.
pub fn wanted(header: &str, size: u64) -> Result<Wanted, Unusable> {
    let (unit, listed) = header
        .split_once('=')
        .ok_or(Unusable::Malformed(MALFORMED))?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Err(Unusable::Malformed("Only support bytes range"));
    }
    if listed.split(',').count() > MOST_RANGES {
        return Ok(Wanted::Whole);
    }
    let found = ranges(listed, size.into())?;
    let [(start, end)] = found[..] else {
        return Ok(Wanted::Whole);
    };
    let narrow = |at: i128| u64::try_from(at).map_err(|_| Unusable::Beyond);
    Ok(Wanted::Part {
        start: narrow(start)?,
        end: narrow(end)?,
    })
}

#[cfg(test)]
mod tests {
    use super::{Unusable, Wanted, wanted};

    const fn part(start: u64, end: u64) -> Wanted {
        Wanted::Part { start, end }
    }

    /// The answers are those of Starlette's `FileResponse` for a file of 100 bytes.
    #[test]
    fn a_range_is_read_as_the_python_server_reads_it() {
        assert_eq!(wanted("bytes=10-", 100), Ok(part(10, 100)));
        assert_eq!(wanted("Bytes = 0-9", 100), Ok(part(0, 10)));
        assert_eq!(wanted("bytes=-10", 100), Ok(part(90, 100)));
        assert_eq!(wanted("bytes=-500", 100), Ok(part(0, 100)));
        assert_eq!(wanted("bytes=90-500", 100), Ok(part(90, 100)));
        assert_eq!(wanted("bytes=0-9,5-19", 100), Ok(part(0, 20)));
        assert_eq!(wanted("bytes=0-1,5-6", 100), Ok(Wanted::Whole));
        assert_eq!(wanted("bytes=100-", 100), Err(Unusable::Beyond));
        assert_eq!(wanted("bytes=--5", 100), Err(Unusable::Beyond));
        let malformed = |words| Err(Unusable::Malformed(words));
        assert_eq!(wanted("bytes", 100), malformed("Malformed range header."));
        assert_eq!(
            wanted("lines=1-", 100),
            malformed("Only support bytes range")
        );
        let none = "Range header: range must be requested";
        assert_eq!(wanted("bytes=a-b,-", 100), malformed(none));
        let backwards = "Range header: start must be less than end";
        assert_eq!(wanted("bytes=9-3", 100), malformed(backwards));
    }
}
