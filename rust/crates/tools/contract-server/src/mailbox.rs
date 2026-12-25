/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.280946
+ Revised: 	2026/12/25 15:41:06.989881
*/

//! Takes the letters a real server would send, and keeps the last code one of them had.

use std::sync::{Arc, Mutex, PoisonError};

use renar_outside_mail::{Letter, MailStatus, Mailer, Sending};

/// What stands before the code in a letter.
const BEFORE_CODE: &str = "Your confirmation code is: ";

/// See the module.
#[derive(Clone, Default)]
pub struct Mailbox(Arc<Mutex<Option<String>>>);

impl Mailbox {
    fn keep(&self, code: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = code;
    }

    /// The code of the last letter that had one.
    pub fn last_code(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Forgets it.
    pub fn empty(&self) {
        self.keep(None);
    }
}

impl Mailer for Mailbox {
    /// Answers what a server without a key of the mail service would, as the recorded one was.
    fn send(&self, letter: Letter) -> Sending<'_> {
        let after = letter.text.split_once(BEFORE_CODE);
        if let Some(code) = after.and_then(|(_, rest)| rest.lines().next()) {
            self.keep(Some(code.to_owned()));
        }
        Box::pin(std::future::ready(MailStatus::NotConfigured))
    }
}
