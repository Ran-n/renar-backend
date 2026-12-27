/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.195090
+ Revised: 	2026/12/27 21:29:39.765726
*/

//! How many wrong passwords and codes a name gets.
//!
//! Two budgets: one per name and address, which refuses, so guessing at one account from one
//! place stops while its owner signs in from another; and one per name whatever the address,
//! much higher. For a password that one only slows wrong answers, so nobody can lock an owner
//! out; for a guess at a secret already proven (an authenticator code) it refuses too.

use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use renar_model_auth::username_key;

use crate::Limits;
use crate::limits::over;
use crate::network::network_of;
use crate::window::{Hits, Windows, wait_s};

/// The longest typed name that can be somebody's, in characters: an address has at most 254, and
/// the rest is room for spaces and signs nobody sees.
const LONGEST_NAME: usize = 1000;

/// Whether a typed text is too long to be anyone's name or address. Finding what else it could be
/// spelt like would take long, so nobody looks for it.
#[must_use]
pub fn is_nobodys(name: &str) -> bool {
    name.chars().nth(LONGEST_NAME).is_some()
}

/// A typed name as it is counted. One that is nobody's has no other spelling.
fn hash_of(name: &str) -> [u8; 32] {
    let hash = if is_nobodys(name) {
        blake3::hash(name.as_bytes())
    } else {
        blake3::hash(username_key(name).as_bytes())
    };
    hash.into()
}

/// What attempts are counted against.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// What someone typed, whether or not an account answers to it: its hash, which takes the
    /// same little memory however long the text was.
    Typed([u8; 32]),
    /// Signing in to an account, however it was named.
    Login(i32),
    /// An account's authenticator codes, wherever they are asked for.
    AuthenticatorCode(i32),
    /// An account's password, asked again of whoever is signed in to it.
    PasswordAgain(i32),
    /// The same for a name typed at the panel's sign-in, apart from the app's.
    PanelPassword([u8; 32]),
}

impl Subject {
    /// A typed name or address; every spelling of one name counts as the same.
    #[must_use]
    pub fn typed(name: &str) -> Self {
        Self::Typed(hash_of(name))
    }

    /// A name typed at the panel's sign-in, under the same rule.
    #[must_use]
    pub fn panel(name: &str) -> Self {
        Self::PanelPassword(hash_of(name))
    }
}

/// One counted guess, which [`Budgets::refund`] takes back.
#[derive(Debug, Clone)]
pub struct Guess {
    /// What it was counted against.
    pub subject: Subject,
    /// The network it came from.
    pub ip: String,
    at: DateTime<Utc>,
}

#[derive(Default)]
struct Failures {
    from_address: Windows<(Subject, String)>,
    from_anywhere: Windows<Subject>,
}

/// The attempts counted so far. A right password or code forgets them.
#[derive(Default)]
pub struct Budgets(Mutex<Failures>);

impl Budgets {
    fn failures(&self) -> MutexGuard<'_, Failures> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts one attempt, before it is checked, so attempts sent together can't all slip by.
    ///
    /// # Errors
    ///
    /// The seconds to wait, when a budget is spent; nothing is counted then.
    pub fn reserve(
        &self,
        guess: (Subject, &str),
        limits: &Limits,
        now: DateTime<Utc>,
    ) -> Result<Guess, i64> {
        let (subject, ip) = (guess.0, network_of(guess.1));
        let window = limits.login_window();
        let spent = |hits: &Hits, limit| {
            hits.front()
                .filter(|_| over(hits.len() + 1, limit))
                .copied()
        };
        let mut failures = self.failures();
        let Failures {
            from_address,
            from_anywhere,
        } = &mut *failures;
        let here = from_address.within((subject.clone(), ip.clone()), window, now);
        let anywhere = from_anywhere.within(subject.clone(), window, now);
        let is_signed_in = matches!(
            subject,
            Subject::AuthenticatorCode(_) | Subject::PasswordAgain(_)
        );
        let everywhere = is_signed_in
            .then(|| spent(anywhere, limits.login_backoff_account_threshold))
            .flatten();
        if let Some(first) = spent(here, limits.login_backoff_threshold).or(everywhere) {
            return Err(wait_s(first, window, now));
        }
        here.push_back(now);
        anywhere.push_back(now);
        Ok(Guess {
            subject,
            ip,
            at: now,
        })
    }

    /// Gives back a guess that proved the secret but can't count twice; earlier ones stay.
    pub fn refund(&self, guess: &Guess) {
        let mut failures = self.failures();
        let Failures {
            from_address,
            from_anywhere,
        } = &mut *failures;
        let here = from_address.known(&(guess.subject.clone(), guess.ip.clone()));
        for hits in here.into_iter().chain(from_anywhere.known(&guess.subject)) {
            if let Some(place) = hits.iter().position(|hit| *hit == guess.at) {
                hits.remove(place);
            }
        }
    }

    /// Whether wrong answers for the subject are to be slowed: too many came, from anywhere.
    pub fn is_over_ceiling(&self, subject: &Subject, limits: &Limits, now: DateTime<Utc>) -> bool {
        let mut failures = self.failures();
        let hits = failures
            .from_anywhere
            .within(subject.clone(), limits.login_window(), now);
        over(hits.len() + 1, limits.login_backoff_account_threshold)
    }

    /// Forgets the attempts on a subject after a right answer from `ip`.
    pub fn clear(&self, subject: &Subject, ip: &str) {
        let mut failures = self.failures();
        failures
            .from_address
            .forget(&(subject.clone(), network_of(ip)));
        failures.from_anywhere.forget(subject);
    }

    /// Forgets every attempt on a subject, wherever it came from.
    pub fn reset(&self, subject: &Subject) {
        let mut failures = self.failures();
        failures.from_address.forget_all(|(of, _)| of == subject);
        failures.from_anywhere.forget(subject);
    }

    /// Forgets what no longer counts once there is much of it.
    pub fn sweep(&self, limits: &Limits, now: DateTime<Utc>) {
        let mut failures = self.failures();
        failures.from_address.sweep(limits.login_window(), now);
        failures.from_anywhere.sweep(limits.login_window(), now);
    }
}
