/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:11.512410
+ Revised: 	2026/12/25 19:30:16.674972
*/

//! Sending the letters of a decision again: those that failed, that had nothing to go out with,
//! or that a restart lost.

use axum::http::StatusCode;
use renar_platform_database::panel::{Action, Decision, Outcome};

use super::ledger::Due;
use super::sending::{Claims, send_all};
use crate::acting::Acting;
use crate::stop::Stop;
use crate::target::{not_there, refused};

const CANT: &str = "This statement can't be sent again";
const NAMELESS: &str = "This statement can't be sent again: the name it gave wasn't recorded";

/// Whether its letter should be on its way, and nothing is sending it.
pub fn is_lost(claims: &Claims, decision: &Decision) -> bool {
    decision.email_status == Outcome::Pending && !claims.is_sending(decision.id)
}

/// Whether the letter to whom it falls on is still to be sent, given that they are there.
fn owes_owner(claims: &Claims, decision: &Decision) -> bool {
    let failed = matches!(
        decision.email_status,
        Outcome::Failed | Outcome::NotConfigured
    );
    decision.user_id.is_some() && (failed || is_lost(claims, decision))
}

fn owes_reporters(claims: &Claims, decision: &Decision) -> bool {
    decision.reporters_due > 0 && !claims.is_sending(decision.id)
}

/// Whether there is anything to send again.
pub fn can_resend(claims: &Claims, decision: &Decision) -> bool {
    owes_owner(claims, decision) || owes_reporters(claims, decision)
}

impl Acting<'_> {
    /// Sends what is still due: to whom it falls on, at their present address, and to whoever
    /// reported it and wasn't told.
    ///
    /// # Errors
    ///
    /// When there is no such decision, or nothing of it is due.
    pub async fn resend(self, id: i64) -> Result<(), Stop> {
        let claims = self.app.memory::<Claims>();
        let mut work = self.app.database.begin().await?;
        let decision = work.decision(id).await?;
        let decision = decision.ok_or_else(|| not_there("Decision not found"))?;
        if !can_resend(&claims, &decision) {
            return Err(refused(StatusCode::CONFLICT, CANT));
        }
        // Looked at before the sending is taken on: from then on a lost letter looks sent.
        let to_owner = owes_owner(&claims, &decision);
        let is_nameless =
            decision.action == Action::UsernameReset && decision.new_username.is_none();
        if to_owner && is_nameless {
            return Err(refused(StatusCode::CONFLICT, NAMELESS));
        }
        let owner = match decision.user_id.filter(|_| to_owner) {
            Some(owner) => work.person(owner.into()).await?,
            None => None,
        };
        if owner.is_some() {
            work.note_statement(decision.id, Outcome::Pending).await?;
        }
        if !claims.claim(decision.id) {
            return Err(refused(StatusCode::CONFLICT, CANT));
        }
        if let Err(failure) = work.commit().await {
            claims.release(decision.id);
            return Err(failure.into());
        }
        let due = Due {
            decision_id: decision.id,
            owner,
        };
        send_all(self.app, vec![due]);
        let who = self.who;
        tracing::info!("admin={who} resent the statement of decision id={id}");
        Ok(())
    }
}
