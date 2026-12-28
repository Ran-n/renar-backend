/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.370041
+ Revised: 	2026/12/28 13:19:16.602951
*/

//! Which answer goes beneath which comment. A file has them in any order, and names each by an
//! id of the server it is from. So an answer waits until what it answers is settled: written,
//! or left out, and then it is left out too.

use std::collections::{HashMap, VecDeque};

use crate::limits::MOST_DEPTH;

/// A comment that was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// Its number here.
    pub id: i32,
    /// How many comments are above it.
    pub depth: usize,
}

/// What became of a comment of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// It was written, or was there already.
    Written(Written),
    /// It was too deep in its thread, and all beneath it are too.
    TooDeep,
    /// It couldn't be used, so nothing beneath it can.
    Skipped,
}

/// Where an answer goes once what it answers is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// Beneath this one, so deep.
    Beneath(Written),
    /// Nowhere: it would never be shown.
    TooDeep,
    /// Nowhere: what it answers was left out.
    Orphaned,
}

/// The comments that these answers go beneath.
pub fn answered<A>(answers: &[(A, Fate)]) -> Vec<i32> {
    let above = answers.iter().filter_map(|(_, fate)| match fate {
        Fate::Beneath(above) => Some(above.id),
        Fate::TooDeep | Fate::Orphaned => None,
    });
    above.collect()
}

/// The comments of a file by their ids there, and the answers that wait for them.
#[derive(Debug)]
pub struct Threads<A> {
    settled: HashMap<String, Settled>,
    waiting: HashMap<String, Vec<A>>,
    /// The ids waited for, in the order they first came up.
    order: Vec<String>,
}

impl<A> Default for Threads<A> {
    fn default() -> Self {
        Self {
            settled: HashMap::new(),
            waiting: HashMap::new(),
            order: Vec::new(),
        }
    }
}

impl<A> Threads<A> {
    /// Notes what became of a comment.
    pub fn settle(&mut self, id: String, settled: Settled) {
        self.settled.insert(id, settled);
    }

    /// Has an answer wait for what it answers.
    pub fn wait(&mut self, parent: String, answer: A) {
        let waiting = self.waiting.entry(parent.clone()).or_default();
        if waiting.is_empty() {
            self.order.push(parent);
        }
        waiting.push(answer);
    }

    /// The comments that are settled and answered.
    pub fn ready(&mut self) -> VecDeque<String> {
        let order = std::mem::take(&mut self.order);
        let is_settled = |id: &String| self.settled.contains_key(id);
        order.into_iter().filter(is_settled).collect()
    }

    /// The answers to a settled comment, with where they go. They wait no longer.
    fn answers(&mut self, id: &str) -> (Fate, Vec<A>) {
        let fate = match self.settled.get(id) {
            Some(Settled::Written(parent)) if parent.depth + 1 < MOST_DEPTH => {
                Fate::Beneath(*parent)
            }
            Some(Settled::Written(_) | Settled::TooDeep) => Fate::TooDeep,
            Some(Settled::Skipped) | None => Fate::Orphaned,
        };
        (fate, self.waiting.remove(id).unwrap_or_default())
    }

    /// The next answers, at most so many, with where they go. What they answer is settled, so that it can
    /// be held before the first of them is written. The ids of those that are written then go to the end
    /// of `ready`.
    pub fn next(&mut self, ready: &mut VecDeque<String>, most: usize) -> Vec<(A, Fate)> {
        let mut next = Vec::new();
        while next.len() < most {
            let Some(parent) = ready.pop_front() else {
                break;
            };
            let (fate, mut answers) = self.answers(&parent);
            let rest = answers.split_off(answers.len().min(most - next.len()));
            if !rest.is_empty() {
                self.waiting.insert(parent.clone(), rest);
                ready.push_front(parent);
            }
            next.extend(answers.into_iter().map(|answer| (answer, fate)));
        }
        next
    }

    /// How many answers still wait: what they answer isn't in the file.
    pub fn left(&self) -> usize {
        self.waiting.values().map(Vec::len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many answers to one comment go over several steps, and what answers them comes after.
    #[test]
    fn answers_come_a_few_at_a_time_once_what_they_answer_is_settled() {
        let mut threads = Threads::default();
        for (parent, answer) in [("a", 1), ("a", 2), ("a", 3), ("1", 4), ("lost", 5)] {
            threads.wait(parent.to_owned(), answer);
        }
        let written = Settled::Written(Written { id: 9, depth: 0 });
        threads.settle("a".to_owned(), written);
        let mut ready = threads.ready();
        let mut steps = Vec::new();
        loop {
            let some = threads.next(&mut ready, 2);
            if some.is_empty() {
                break;
            }
            for (answer, _) in &some {
                threads.settle(answer.to_string(), Settled::TooDeep);
                ready.push_back(answer.to_string());
            }
            let above = answered(&some);
            steps.push((some.into_iter().map(|(one, _)| one).collect(), above));
        }
        let expected = [(vec![1, 2], vec![9, 9]), (vec![3, 4], vec![9])];
        assert_eq!(steps, expected);
        assert_eq!(threads.left(), 1);
    }
}
