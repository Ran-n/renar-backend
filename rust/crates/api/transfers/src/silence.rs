/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.021250
+ Revised: 	2026/12/28 04:21:26.021250
*/

//! A catalogue that gives no answer. An import has thousands of rows and asks about each, so once
//! a few questions in a row had none, it goes on with what is in the file; the daily tasks ask for the
//! rest.

use std::sync::atomic::{AtomicUsize, Ordering};

use renar_outside_tmdb::TmdbError;

use crate::limits::MOST_UNANSWERED;

/// How often in a row a catalogue gave no answer to an import. Rows are looked up side by side.
#[derive(Debug, Default)]
pub struct Silence(AtomicUsize);

impl Silence {
    /// Whether it isn't asked any more.
    pub fn is_lasting(&self) -> bool {
        self.0.load(Ordering::Relaxed) >= MOST_UNANSWERED
    }

    /// Notes that a question was answered. That there is no such thing is an answer.
    pub fn answered(&self) {
        if !self.is_lasting() {
            self.0.store(0, Ordering::Relaxed);
        }
    }

    /// Notes that one wasn't.
    pub fn unanswered(&self) {
        if !self.is_lasting() && self.0.fetch_add(1, Ordering::Relaxed) + 1 == MOST_UNANSWERED {
            tracing::warn!("import: a catalogue is silent and isn't asked any more");
        }
    }

    /// Notes what the film catalogue told.
    pub fn note<T>(&self, told: &Result<T, TmdbError>) {
        match told {
            Ok(_) | Err(TmdbError::NotFound) => self.answered(),
            Err(_) => self.unanswered(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Silence, TmdbError};

    #[test]
    fn only_failures_in_a_row_make_it_last() {
        let silence = Silence::default();
        silence.unanswered();
        silence.unanswered();
        silence.note(&Err::<(), _>(TmdbError::NotFound));
        silence.unanswered();
        silence.unanswered();
        assert!(!silence.is_lasting());
        silence.unanswered();
        assert!(silence.is_lasting());
        silence.answered();
        assert!(silence.is_lasting(), "it was on its way before");
    }
}
