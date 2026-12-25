/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:25:34.803984
+ Revised: 	2026/12/25 18:34:04.970100
*/

//! A post office that keeps the letters it was given.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use renar_api_shared::Outside;
use renar_outside_mail::{Letter, MailStatus, Mailer, Sending};

use crate::around::nobody;

/// See the module.
#[derive(Default)]
pub struct Post {
    letters: Mutex<Vec<Letter>>,
    refused: Mutex<BTreeSet<&'static str>>,
}

impl Post {
    pub fn new() -> (Arc<Self>, Outside) {
        let post = Arc::new(Self::default());
        let mut outside = nobody();
        outside.mailer = post.clone();
        (post, outside)
    }

    /// Fails for these accounts, and no more for others.
    pub fn refuse(&self, names: &[&'static str]) {
        *self.refused.lock().expect("a list") = names.iter().copied().collect();
    }

    /// The letters since the last time, by whom they were for.
    pub fn taken(&self) -> Vec<(String, String)> {
        let letters = std::mem::take(&mut *self.letters.lock().expect("letters"));
        let name = |to: &str| to.split('@').next().unwrap_or_default().to_owned();
        let mut taken: Vec<_> = letters
            .into_iter()
            .map(|letter| {
                (
                    name(&letter.to),
                    format!("{}\n{}\n{}", letter.subject, letter.text, letter.html),
                )
            })
            .collect();
        taken.sort();
        taken
    }
}

impl Mailer for Post {
    fn send(&self, letter: Letter) -> Sending<'_> {
        let name = letter.to.split('@').next().unwrap_or_default().to_owned();
        self.letters.lock().expect("letters").push(letter);
        let is_refused = self.refused.lock().expect("a list").contains(name.as_str());
        let status = if is_refused {
            MailStatus::Failed
        } else {
            MailStatus::Sent
        };
        Box::pin(std::future::ready(status))
    }
}
