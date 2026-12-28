/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.439390
+ Revised: 	2026/12/28 20:04:19.282072
*/

//! Telling every account that wasn't told yet, after the answer to whoever asked for it.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, PoisonError};

use chrono::{NaiveDate, Utc};
use renar_api_shared::{App, patiently};
use renar_outside_mail::{Letter, MailStatus, Sender};
use renar_platform_database::panel::{Person, UnmailedNotice};
use renar_platform_database::{Failure, Notice};

use super::message::Message;
use super::{DATED, NOTICE};

const KIND: &str = "legal_update";
const BATCH: i64 = 200;
/// After so many refused letters in a row the service is taken to refuse them all.
const MOST_REFUSED: u32 = 20;
const NO_SERVICE: &str = "e-mail isn't set up on this server, so none was sent";
const ALL_REFUSED: &str =
    "the mail service refuses every letter, so the run stopped; send again to go on";

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Accounts told, and those of them told in the app.
    told: u32,
    notified: u32,
    mailed: u32,
    failed: u32,
    error: Option<&'static str>,
}

impl Outcome {
    /// Counts the letter to the account `id`.
    fn count(&mut self, id: i32, status: MailStatus) {
        if status == MailStatus::Sent {
            self.mailed += 1;
        } else {
            self.failed += 1;
            tracing::warn!("legal notice e-mail to user id={id} not sent; next run tries it");
        }
    }

    /// The same in words.
    pub fn told(&self) -> String {
        let error = self.error.map(|error| format!(" {error}."));
        format!(
            "{} accounts told ({} in the app), {} e-mails sent, {} failed.{}",
            self.told,
            self.notified,
            self.mailed,
            self.failed,
            error.unwrap_or_default()
        )
    }
}

/// How the last run ended, and whether one is going on.
#[derive(Default)]
pub struct LastRun {
    is_running: AtomicBool,
    /// The last account whose letter was refused when a run stopped for that; 0 after any other end.
    /// The next run begins after it, or addresses that are never taken would stop each at the same
    /// place.
    stopped_at: AtomicI32,
    outcome: Mutex<Option<Outcome>>,
}

impl LastRun {
    /// The same in words; nothing before the first.
    pub fn told(&self) -> String {
        let outcome = self.outcome.lock().unwrap_or_else(PoisonError::into_inner);
        let told = |outcome: &Outcome| format!("Last run: {}", outcome.told());
        outcome.as_ref().map(told).unwrap_or_default()
    }

    fn end(&self, outcome: Outcome) {
        tracing::warn!(
            "legal notices: {} accounts told ({} in the app), {} e-mails sent, {} failed{}",
            outcome.told,
            outcome.notified,
            outcome.mailed,
            outcome.failed,
            outcome
                .error
                .map(|error| format!("; {error}"))
                .unwrap_or_default()
        );
        let mut last = self.outcome.lock().unwrap_or_else(PoisonError::into_inner);
        *last = Some(outcome);
    }
}

/// Writes down that one account is told, with its notification. Whether it was: another run may
/// have been first, and the account may be gone.
async fn note(app: &App, (person, applies_on): (&Person, NaiveDate)) -> Result<bool, Failure> {
    let mut work = app.database.begin_giving_way().await?;
    if !work.note_legal_notice(person, (DATED, applies_on)).await? {
        return Ok(false);
    }
    if !person.banned {
        let message = Message::new(&person.language, &person.username, applies_on);
        let notice = Notice {
            kind: KIND,
            title: &message.title,
            body: &message.body,
            entry_id: None,
            episode: None,
        };
        work.notify(person.id, &notice).await?;
    }
    work.commit().await?;
    Ok(true)
}

/// Tells one account. One that somebody else holds for long, as its deletion does, holds the others
/// up no longer than that: the next run tells it, if it is still there.
async fn tell(app: &App, to: (&Person, NaiveDate), outcome: &mut Outcome) -> Result<(), Failure> {
    let person = to.0;
    match patiently(|| note(app, to)).await {
        Ok(true) => {
            outcome.told += 1;
            outcome.notified += u32::from(!person.banned);
        }
        Ok(false) => {}
        Err(failure) if failure.gave_way() => {
            let id = person.id;
            tracing::warn!("user id={id} isn't told of the legal texts yet: {failure}");
        }
        Err(failure) => return Err(failure),
    }
    Ok(())
}

async fn tell_all(app: &App, outcome: &mut Outcome) -> Result<(), Failure> {
    let applies_on = Utc::now().date_naive() + NOTICE;
    let mut last = 0;
    loop {
        let mut work = app.database.begin().await?;
        let people = work.untold_after(last, (DATED, BATCH)).await?;
        drop(work);
        let Some(end) = people.last() else {
            return Ok(());
        };
        last = end.id;
        for person in &people {
            tell(app, (person, applies_on), outcome).await?;
        }
    }
}

async fn mail(app: &App, due: &UnmailedNotice) -> MailStatus {
    let person = &due.person;
    let message = Message::new(&person.language, &person.username, due.applies_on);
    let site = app.site();
    let letter = Letter {
        from: Sender {
            name: site.email_sender_name.clone(),
            address: site.email_sender_address.clone(),
        },
        to: person.email.clone(),
        subject: message.subject,
        html: message.html,
        text: message.text,
    };
    app.mailer.send(letter).await
}

/// Sends the first e-mail due to an account after `last` and up to `end`. Whose it was and how it
/// went; nothing when none is due. The one place where a row is held while an outside service is
/// asked, so that two runs never write to the same account.
async fn mail_next(
    app: &App,
    (last, end): (i32, i32),
) -> Result<Option<(i32, MailStatus)>, Failure> {
    let mut work = app.database.begin().await?;
    let due = work.hold_unmailed_after(last, DATED).await?;
    let Some(due) = due.filter(|due| due.person.id <= end) else {
        return Ok(None);
    };
    let id = due.person.id;
    let status = mail(app, &due).await;
    if status == MailStatus::Sent {
        work.note_legal_mail(id, DATED).await?;
        work.commit().await?;
    }
    Ok(Some((id, status)))
}

/// Sends the e-mails that are due, first to the accounts after the one the last run stopped at and
/// then to those before. It stops when there is no use in going on.
async fn mail_all(app: &App, outcome: &mut Outcome) -> Result<(), Failure> {
    let last_run = app.memory::<LastRun>();
    let start = last_run.stopped_at.swap(0, Ordering::SeqCst);
    let mut refused = 0;
    for (mut last, end) in [(start, i32::MAX), (0, start)] {
        while let Some((id, status)) = mail_next(app, (last, end)).await? {
            last = id;
            refused = match status {
                MailStatus::Sent => 0,
                MailStatus::Failed => refused + 1,
                MailStatus::NotConfigured => {
                    outcome.error = Some(NO_SERVICE);
                    return Ok(());
                }
            };
            outcome.count(id, status);
            if refused == MOST_REFUSED {
                last_run.stopped_at.store(id, Ordering::SeqCst);
                outcome.error = Some(ALL_REFUSED);
                return Ok(());
            }
        }
    }
    Ok(())
}

async fn run(app: &App, outcome: &mut Outcome) -> Result<(), Failure> {
    tell_all(app, outcome).await?;
    mail_all(app, outcome).await
}

/// Does a run, unless one is going on, and gives how it went.
///
/// # Errors
///
/// When the database fails, which is noted as the last run's end too.
pub async fn run_now(app: &App) -> Result<Outcome, Failure> {
    let last = app.memory::<LastRun>();
    let mut outcome = Outcome::default();
    if last.is_running.swap(true, Ordering::SeqCst) {
        outcome.error = Some("a send is already running");
        last.end(outcome.clone());
        return Ok(outcome);
    }
    let done = run(app, &mut outcome).await;
    if let Err(failure) = &done {
        tracing::error!("legal notices: the run failed: {failure}");
        outcome.error = Some("the run failed; see the server log");
    }
    last.is_running.store(false, Ordering::SeqCst);
    last.end(outcome.clone());
    done.map(|()| outcome)
}

/// Starts a run that goes on by itself.
pub fn start(app: &App) {
    let runner = app.clone();
    // How it went is on the page and in the log.
    app.later(async move { drop(run_now(&runner).await) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_told_in_words() {
        let last = LastRun::default();
        assert_eq!(last.told(), "");
        last.end(Outcome {
            told: 3,
            notified: 2,
            mailed: 1,
            failed: 1,
            error: Some("a send is already running"),
        });
        let told = "Last run: 3 accounts told (2 in the app), 1 e-mails sent, 1 failed. \
            a send is already running.";
        assert_eq!(last.told(), told);
    }
}
