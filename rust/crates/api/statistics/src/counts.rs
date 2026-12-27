/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.026021
+ Revised: 	2026/12/27 18:12:53.044760
*/

//! Counting by name, remembering which name came first: ties are broken that way.

use serde::{Serialize, Serializer};

/// See the module.
#[derive(Debug)]
pub struct Counts<K>(Vec<(K, i64)>);

impl<K> Default for Counts<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: PartialEq + Clone> Counts<K> {
    /// Adds to the count of a name.
    pub fn add(&mut self, name: &K, count: i64) {
        match self.0.iter_mut().find(|(known, _)| known == name) {
            Some((_, total)) => *total += count,
            None => self.0.push((name.clone(), count)),
        }
    }

    /// Counts a name that isn't here yet, which nothing checks: the caller names each once.
    pub fn push(&mut self, name: K, count: i64) {
        self.0.push((name, count));
    }

    /// The same counts under other names.
    pub fn named<N>(self, name: impl Fn(K) -> N) -> Counts<N> {
        let counts = self.0.into_iter();
        Counts(counts.map(|(known, count)| (name(known), count)).collect())
    }

    /// The `most` largest, the first seen first among equals.
    pub fn most_common(&self, most: usize) -> Vec<(K, i64)> {
        let mut sorted = self.0.clone();
        sorted.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        sorted.truncate(most);
        sorted
    }
}

/// An object of an answer, the names in the order they were first seen.
impl Serialize for Counts<String> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.0.iter().map(|(name, count)| (name, count)))
    }
}
