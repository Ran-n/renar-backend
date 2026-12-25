/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:28:59.392122
+ Revised: 	2026/12/25 18:30:46.371645
*/

//! Recognising a title by a name that somebody else wrote: an export of another app, or a person.
//! A wrong guess in someone's library is worse than none.

use std::cmp::Reverse;
use std::collections::HashMap;

use renar_model_auth::{casefold, strip};

const YEAR_DIGITS: usize = 4;
/// In a text this long, a letter that is more than a hundredth of it says nothing.
const LONG_TEXT: usize = 200;

/// A name without the year at its end, and that year: `Shogun 1980`, `Shogun (1980)`. The film
/// catalogue finds nothing with the year in the name. A bracket stays with the name, as the
/// Python server leaves it: the catalogue passes over it.
#[must_use]
pub fn without_year(name: &str) -> (&str, Option<&str>) {
    let whole = strip(name);
    let start = whole.strip_suffix(')').unwrap_or(whole);
    let Some(at) = start.len().checked_sub(YEAR_DIGITS) else {
        return (name, None);
    };
    let Some((before, year)) = start.split_at_checked(at) else {
        return (name, None);
    };
    let is_year = (year.starts_with("19") || year.starts_with("20"))
        && year.bytes().all(|byte| byte.is_ascii_digit());
    let base = before.trim_end();
    if is_year && base.chars().nth(1).is_some() {
        (base, Some(year))
    } else {
        (name, None)
    }
}

const fn is_east_asian(char: char) -> bool {
    matches!(char, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}')
}

/// A Japanese or Chinese name without its spaces, when it has any. Those scripts have none of their
/// own, and one in another place is enough for the film catalogue to find nothing.
#[must_use]
pub fn without_spaces(name: &str) -> Option<String> {
    (name.contains(' ') && name.contains(is_east_asian)).then(|| name.replace(' ', ""))
}

/// Two texts, and where each letter of the second one is.
struct Pair {
    one: Vec<char>,
    other: Vec<char>,
    places: HashMap<char, Vec<usize>>,
}

/// A part of each text: from where to where.
type Parts = ((usize, usize), (usize, usize));

impl Pair {
    fn new(one: &str, other: &str) -> Self {
        let letters = |text: &str| casefold(strip(text)).chars().collect::<Vec<_>>();
        let (one, other) = (letters(one), letters(other));
        let mut places: HashMap<char, Vec<usize>> = HashMap::new();
        for (at, char) in other.iter().enumerate() {
            places.entry(*char).or_default().push(at);
        }
        if other.len() >= LONG_TEXT {
            let most = other.len() / 100 + 1;
            places.retain(|_, places| places.len() <= most);
        }
        Self { one, other, places }
    }

    /// The runs of same letters that end with one letter of the first text, by where they end in
    /// the second, given those that end with the letter before.
    fn runs(&self, at: usize, before: &HashMap<usize, usize>) -> HashMap<usize, usize> {
        let places = self.places.get(&self.one[at]).into_iter().flatten();
        let run = |place: &usize| {
            let shorter = place.checked_sub(1).and_then(|place| before.get(&place));
            (*place, shorter.copied().unwrap_or(0) + 1)
        };
        places.map(run).collect()
    }

    /// The longest run of letters that both parts have, the earliest of equals: where it begins in
    /// each, and its length.
    fn longest(&self, ((from, to), (low, high)): Parts) -> (usize, usize, usize) {
        let mut best = (from, low, 0);
        let mut ending = HashMap::new();
        for at in from..to {
            ending = self.runs(at, &ending);
            ending.retain(|place, _| (low..high).contains(place));
            let longest = ending
                .iter()
                .max_by_key(|(place, length)| (**length, Reverse(**place)));
            if let Some((&place, &length)) = longest.filter(|(_, length)| **length > best.2) {
                best = (at + 1 - length, place + 1 - length, length);
            }
        }
        self.widened(best, ((from, to), (low, high)))
    }

    /// The run with the letters beside it that are the same, which may be ones that say nothing.
    fn widened(
        &self,
        (mut at, mut place, mut length): (usize, usize, usize),
        ((from, to), (low, high)): Parts,
    ) -> (usize, usize, usize) {
        while at > from && place > low && self.one[at - 1] == self.other[place - 1] {
            (at, place, length) = (at - 1, place - 1, length + 1);
        }
        while at + length < to
            && place + length < high
            && self.one[at + length] == self.other[place + length]
        {
            length += 1;
        }
        (at, place, length)
    }

    /// How many letters the two have in common, in the same order.
    fn common(&self) -> usize {
        let mut common = 0;
        let mut left = vec![((0, self.one.len()), (0, self.other.len()))];
        while let Some(((from, to), (low, high))) = left.pop() {
            let (at, place, length) = self.longest(((from, to), (low, high)));
            if length == 0 {
                continue;
            }
            common += length;
            left.push(((from, at), (low, place)));
            left.push(((at + length, to), (place + length, high)));
        }
        common
    }
}

/// How alike two names are, from 0 to 1, whatever their case: what Python's
/// `difflib.SequenceMatcher` calls their ratio, because the limits were chosen with it.
#[must_use]
pub fn likeness(one: &str, other: &str) -> f64 {
    let pair = Pair::new(one, other);
    let total = pair.one.len() + pair.other.len();
    if total == 0 {
        return 1.0;
    }
    let number = |count: usize| f64::from(u32::try_from(count).unwrap_or(u32::MAX));
    2.0 * number(pair.common()) / number(total)
}
