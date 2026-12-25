/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.826327
+ Revised: 	2026/12/25 19:45:13.347429
*/

//! How alike two names are, as Python's `difflib` has it: which of a few near names is taken for
//! a title is decided by thresholds that were set with its numbers.

use std::collections::HashMap;

/// From this length on, letters that make up more than a hundredth of a text don't start a match.
const LONG: usize = 200;

/// A run that two texts have in common: where it begins in each, and how long it is.
#[derive(Clone, Copy)]
struct Run {
    left: usize,
    right: usize,
    length: usize,
}

/// A part of both texts, by where it begins and ends in each.
#[derive(Clone, Copy)]
struct Part {
    left: (usize, usize),
    right: (usize, usize),
}

impl Run {
    /// This one, or the one that ends before these places if it is longer.
    const fn or_longer(self, left: usize, (right, length): (usize, usize)) -> Self {
        if length > self.length {
            Self {
                left: left - length,
                right: right - length,
                length,
            }
        } else {
            self
        }
    }
}

struct Texts {
    left: Vec<char>,
    right: Vec<char>,
    /// Where each letter of the right one is.
    places: HashMap<char, Vec<usize>>,
}

impl Texts {
    fn of(left: &str, right: &str) -> Self {
        let right: Vec<char> = right.chars().collect();
        let mut places: HashMap<char, Vec<usize>> = HashMap::new();
        for (place, letter) in right.iter().enumerate() {
            places.entry(*letter).or_default().push(place);
        }
        if right.len() >= LONG {
            places.retain(|_, found| found.len() <= right.len() / 100 + 1);
        }
        Self {
            left: left.chars().collect(),
            right,
            places,
        }
    }

    /// The longest run of a part, the first one if there are several.
    fn longest(&self, part: Part) -> Run {
        let mut best = Run {
            left: part.left.0,
            right: part.right.0,
            length: 0,
        };
        // How long the run is that ends at each place of the right one.
        let mut ending: HashMap<usize, usize> = HashMap::new();
        for left in part.left.0..part.left.1 {
            let mut now = HashMap::new();
            let places = self.places.get(&self.left[left]);
            let within = |place: &&usize| (part.right.0..part.right.1).contains(*place);
            for right in places.into_iter().flatten().filter(within) {
                let before = right.checked_sub(1).and_then(|before| ending.get(&before));
                let length = before.copied().unwrap_or_default() + 1;
                now.insert(*right, length);
                best = best.or_longer(left + 1, (right + 1, length));
            }
            ending = now;
        }
        self.widened(best, part)
    }

    /// The run with the same letters on both sides of it, which may be too common to start one.
    fn widened(&self, mut run: Run, part: Part) -> Run {
        while run.left > part.left.0
            && run.right > part.right.0
            && self.left[run.left - 1] == self.right[run.right - 1]
        {
            run.left -= 1;
            run.right -= 1;
            run.length += 1;
        }
        while run.left + run.length < part.left.1
            && run.right + run.length < part.right.1
            && self.left[run.left + run.length] == self.right[run.right + run.length]
        {
            run.length += 1;
        }
        run
    }

    /// How many letters are in the runs they have in common: the longest, and those of what is
    /// left on either side of it.
    fn common(&self) -> usize {
        let mut parts = vec![Part {
            left: (0, self.left.len()),
            right: (0, self.right.len()),
        }];
        let mut common = 0;
        while let Some(part) = parts.pop() {
            let run = self.longest(part);
            if run.length == 0 {
                continue;
            }
            common += run.length;
            parts.push(Part {
                left: (part.left.0, run.left),
                right: (part.right.0, run.right),
            });
            parts.push(Part {
                left: (run.left + run.length, part.left.1),
                right: (run.right + run.length, part.right.1),
            });
        }
        common
    }
}

/// From 0, nothing in common, to 1, the same.
#[expect(clippy::cast_precision_loss, reason = "names are short")]
pub fn likeness(left: &str, right: &str) -> f64 {
    let texts = Texts::of(left, right);
    let letters = texts.left.len() + texts.right.len();
    if letters == 0 {
        return 1.0;
    }
    2.0 * texts.common() as f64 / letters as f64
}

#[cfg(test)]
mod tests {
    use super::likeness;

    /// The numbers are those Python's `SequenceMatcher(None, left, right).ratio()` gives.
    #[test]
    fn it_is_as_python_has_it() {
        let common = format!(
            "{}{}lazy",
            "the quick brown fox ".repeat(3),
            "z".repeat(150)
        );
        let others = format!("{}{}", "quick brown lazy ".repeat(2), "z".repeat(180));
        for (left, right, expected) in [
            ("", "", 1.0),
            ("a", "", 0.0),
            ("same", "same", 1.0),
            ("o corpo oberto", "o corpo aberto", 0.928_571_428_571_428_6),
            ("طعم كيلاس", "طعم گيلاس", 0.888_888_888_888_888_8),
            ("abxcd", "abcd", 0.888_888_888_888_888_8),
            ("qabxcd", "abycdf", 0.666_666_666_666_666_6),
            (
                "private thread",
                "private volatile thread",
                0.756_756_756_756_756_8,
            ),
            ("dark", "severance", 0.153_846_153_846_153_85),
            ("banana", "ananas", 0.833_333_333_333_333_4),
            ("wall sina, goodbye", "goodbye, wall sina", 0.5),
            // A letter as common as the z in a text this long starts no match.
            (&common, &others, 0.135_514_018_691_588_77),
            (&others, &common, 0.135_514_018_691_588_77),
        ] {
            let found = likeness(left, right);
            assert!((found - expected).abs() < 1e-12, "{left} {right}: {found}");
        }
    }
}
