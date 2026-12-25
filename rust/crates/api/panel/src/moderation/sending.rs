/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:11.692079
+ Revised: 	2026/12/25 18:17:11.692079
*/

//! Sending the letters of a decision, after the answer to whoever took it.
//!
//! What became of each letter is written down at once, so a restart in between loses none that
//! was sent, and the panel offers the others again.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use renar_api_shared::{ApiError, App};
use renar_outside_mail::{Letter, MailStatus, Sender};
use renar_platform_database::panel::{Decision, Outcome, Person};
use tokio::time::Instant;

use super::ledger::Due;
use super::letters::{Written, to_owner, to_reporter};

/// A claim as old as this belongs to a sending that never ended.
const CLAIMED: Duration = Duration::from_mins(15);

/// The decisions whose letters this server is about to send, and since when.
#[derive(Default)]
pub struct Claims(Mutex<HashMap<i32, Instant>>);

impl Claims {
    fn held(&self) -> MutexGuard<'_, HashMap<i32, Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether they are being sent.
    pub fn is_sending(&self, id: i32) -> bool {
        self.held()
            .get(&id)
            .is_some_and(|since| since.elapsed() < CLAIMED)
    }

    /// Takes the sending on; false when it is being done.
    pub fn claim(&self, id: i32) -> bool {
        let mut held = self.held();
        let is_free = held.get(&id).is_none_or(|since| since.elapsed() >= CLAIMED);
        if is_free {
            held.insert(id, Instant::now());
        }
        is_free
    }

    /// Ends it, however it went.
    pub fn release(&self, id: i32) {
        self.held().remove(&id);
    }
}

async fn mail(app: &App, to: &Person, written: Written) -> Outcome {
    let site = app.site();
    let letter = Letter {
        from: Sender {
            name: site.email_sender_name.clone(),
            address: site.email_sender_address.clone(),
        },
        to: to.email.clone(),
        subject: written.subject,
        html: written.html,
        text: written.text,
    };
    match app.mailer.send(letter).await {
        MailStatus::Sent => Outcome::Sent,
        MailStatus::Failed => Outcome::Failed,
        MailStatus::NotConfigured => Outcome::NotConfigured,
    }
}

async fn tell_owner(app: &App, decision: &Decision, owner: &Person) -> Result<(), ApiError> {
    let outcome = mail(app, owner, to_owner(decision, &owner.language)?).await;
    let mut work = app.database.begin().await?;
    work.note_statement(decision.id, outcome).await?;
    Ok(work.commit().await?)
}

async fn tell_reporter(
    app: &App,
    decision: &Decision,
    (told_id, reporter): &(i32, Person),
) -> Result<(), ApiError> {
    let reader = (reporter.username.as_str(), reporter.language.as_str());
    let outcome = mail(app, reporter, to_reporter(decision, reader)?).await;
    let mut work = app.database.begin().await?;
    work.note_told((decision.id, *told_id), outcome).await?;
    Ok(work.commit().await?)
}

async fn send(app: &App, due: &Due) -> Result<(), ApiError> {
    let id = due.decision_id;
    let mut work = app.database.begin().await?;
    let Some(decision) = work.decision(id.into()).await? else {
        tracing::warn!("moderation decision id={id} is gone: nothing to send");
        return Ok(());
    };
    let reporters = work.untold_reporters(id).await?;
    // No connection is held while a letter is on its way.
    drop(work);
    if let Some(owner) = &due.owner
        && decision.email_status != Outcome::Sent
    {
        tell_owner(app, &decision, owner).await?;
    }
    for reporter in &reporters {
        if let Err(error) = tell_reporter(app, &decision, reporter).await {
            tracing::error!(
                "moderation decision id={id}: telling one reporter failed, the others go on: \
                 {error:?}"
            );
        }
    }
    Ok(())
}

/// Sends what is due, one decision after the other, without keeping anyone waiting. Every one of
/// them must be claimed.
pub fn send_all(app: &App, due: Vec<Due>) {
    if due.is_empty() {
        return;
    }
    let sender = app.clone();
    app.later(async move {
        let claims = sender.memory::<Claims>();
        for due in due {
            let id = due.decision_id;
            if let Err(error) = send(&sender, &due).await {
                tracing::error!("the letters of moderation decision id={id} failed: {error:?}");
            }
            claims.release(id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_decision_is_sent_by_one_at_a_time() {
        let claims = Claims::default();
        assert!(claims.claim(1) && !claims.claim(1) && claims.claim(2));
        claims.release(1);
        assert!(!claims.is_sending(1) && claims.claim(1));
        tokio::time::advance(CLAIMED).await;
        assert!(
            !claims.is_sending(1) && claims.claim(1),
            "a lost sending is tried again"
        );
    }
}
