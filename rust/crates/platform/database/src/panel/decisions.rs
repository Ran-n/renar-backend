/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.208358
+ Revised: 	2026/12/25 18:34:04.693185
*/

//! Moderation decisions: what was done to whom, why, and whether they and the people who
//! reported them were told.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::named::named;
use crate::{Result, Work};

named! {
    /// What a moderator did.
    Action {
        /// A comment was removed.
        CommentRemoved = "comment_removed",
        /// A review was removed.
        ReviewRemoved = "review_removed",
        /// An account was suspended.
        AccountSuspended = "account_suspended",
        /// An account was closed.
        AccountClosed = "account_closed",
        /// An account was given another name.
        UsernameReset = "username_reset",
        /// An account may not write reviews any more.
        ReviewRightsWithdrawn = "review_rights_withdrawn",
        /// A comment stays in spite of its reports.
        CommentReportDismissed = "comment_report_dismissed",
        /// A review stays in spite of its reports.
        ReviewReportDismissed = "review_report_dismissed",
        /// A profile stays in spite of its reports.
        ProfileReportDismissed = "profile_report_dismissed",
    }
}

named! {
    /// Why.
    Reason {
        /// The content is illegal.
        IllegalContent = "illegal_content",
        /// Its author may not share it.
        NoRights = "no_rights",
        /// It harasses, threatens, insults or impersonates.
        Harassment = "harassment",
        /// It is hate speech, violence or self-harm.
        HateOrViolence = "hate_or_violence",
        /// It is sexual content with minors.
        ChildSexualContent = "child_sexual_content",
        /// It is spam or advertising.
        Spam = "spam",
        /// It gets round the measures against abuse.
        Circumvention = "circumvention",
        /// It scrapes.
        Scraping = "scraping",
        /// It disrupts the service.
        Disruption = "disruption",
        /// Nothing is wrong with it.
        NoBreach = "no_breach",
        /// The comment it answered was removed. Only the server gives this one.
        ParentRemoved = "parent_removed",
    }
}

named! {
    /// Whether a letter about a decision reached its reader.
    Outcome {
        /// It is on its way, or was lost with a restart.
        Pending = "pending",
        /// It was sent.
        Sent = "sent",
        /// It couldn't be sent.
        Failed = "failed",
        /// There was nothing to send it with.
        NotConfigured = "not_configured",
        /// There is nobody to tell.
        NotNeeded = "not_needed",
    }
}

impl Action {
    /// Whether it says that a report found nothing.
    #[must_use]
    pub const fn is_dismissal(self) -> bool {
        matches!(
            self,
            Self::CommentReportDismissed
                | Self::ReviewReportDismissed
                | Self::ProfileReportDismissed
        )
    }

    /// Whether it lasts until it is lifted; every other one is over once done.
    #[must_use]
    pub const fn is_lasting(self) -> bool {
        matches!(self, Self::AccountSuspended | Self::ReviewRightsWithdrawn)
    }

    /// Whether whoever reported is told of it.
    #[must_use]
    pub const fn is_told_to_reporters(self) -> bool {
        !matches!(self, Self::UsernameReset | Self::ReviewRightsWithdrawn)
    }
}

/// Someone a letter goes to, or a measure falls on.
#[derive(Debug, Clone, FromRow)]
pub struct Person {
    /// Their account.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// Its address.
    pub email: String,
    /// The language they read.
    pub language: String,
    /// Whether the account is suspended.
    pub banned: bool,
}

/// A decision to be written down.
#[derive(Debug, Clone, Copy)]
pub struct NewDecision<'a> {
    /// What was done.
    pub action: Action,
    /// Why.
    pub reason: Reason,
    /// The facts, in the moderator's words.
    pub note: Option<&'a str>,
    /// Who decided.
    pub moderator: &'a str,
    /// Whom it falls on.
    pub user_id: i32,
    /// What they were called.
    pub username: &'a str,
    /// What they are called now, when that is what was done.
    pub new_username: Option<&'a str>,
    /// The comment or review it is about.
    pub target_id: Option<i32>,
    /// The beginning of what it said.
    pub excerpt: Option<&'a str>,
}

/// A decision.
#[derive(Debug, Clone, FromRow)]
pub struct Decision {
    /// Its id.
    pub id: i32,
    /// What was done.
    #[sqlx(try_from = "String")]
    pub action: Action,
    /// Why.
    #[sqlx(try_from = "String")]
    pub reason: Reason,
    /// The facts, in the moderator's words.
    pub note: Option<String>,
    /// Who decided.
    pub moderator: String,
    /// Whom it falls on, while the account is there.
    pub user_id: Option<i32>,
    /// What they were called.
    pub username: String,
    /// What they are called since, when that is what was done.
    pub new_username: Option<String>,
    /// The beginning of what was removed or kept.
    pub content_excerpt: Option<String>,
    /// Whether someone had reported it.
    pub from_report: bool,
    /// When it was taken.
    pub created_at: DateTime<Utc>,
    /// When its measure ended.
    pub measure_ended_at: Option<DateTime<Utc>>,
    /// Whether the letter to the account's owner was sent.
    #[sqlx(try_from = "String")]
    pub email_status: Outcome,
    /// How many of those who reported were told.
    pub reporters_notified: i32,
    /// How many of them are to be told in all.
    pub reporters: i64,
    /// How many of them weren't yet.
    pub reporters_due: i64,
}

macro_rules! decisions {
    ($rest:literal) => {
        concat!(
            "SELECT id, action::text, reason::text, note, moderator, user_id, username,
                new_username, content_excerpt, from_report, created_at, measure_ended_at,
                email_status::text, reporters_notified,
                (SELECT count(*) FROM moderation_decision_reporters r
                    WHERE r.decision_id = d.id) AS reporters,
                (SELECT count(*) FROM moderation_decision_reporters r
                    WHERE r.decision_id = d.id AND r.email_status <> 'sent') AS reporters_due
            FROM moderation_decisions d ",
            $rest
        )
    };
}

impl Work {
    /// Writes a decision down, with those who reported what it is about. Do it while the account
    /// is still there.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn add_decision(&mut self, new: &NewDecision<'_>, reporters: &[i32]) -> Result<i32> {
        let now = Utc::now();
        let letter = if new.action.is_dismissal() {
            Outcome::NotNeeded
        } else {
            Outcome::Pending
        };
        let add = "INSERT INTO moderation_decisions (action, reason, note, moderator, user_id,
                username, new_username, target_id, content_excerpt, from_report, created_at,
                measure_ended_at, email_status, reporters_notified)
            VALUES ($1::moderationaction, $2::moderationreason, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, $12, $13::mailstatus, 0) RETURNING id";
        let add = sqlx::query_scalar(add).bind(new.action.name());
        let add = add.bind(new.reason.name()).bind(new.note);
        let add = add.bind(new.moderator).bind(new.user_id);
        let add = add.bind(new.username).bind(new.new_username);
        let add = add.bind(new.target_id).bind(new.excerpt);
        let add = add.bind(!reporters.is_empty()).bind(now);
        let ended = (!new.action.is_lasting()).then_some(now);
        let add = add.bind(ended).bind(letter.name());
        let id = add.fetch_one(&mut *self.0).await?;
        if new.action.is_told_to_reporters() && !reporters.is_empty() {
            let name = "INSERT INTO moderation_decision_reporters
                    (decision_id, reporter_id, email_status)
                SELECT $1, reporter, 'pending' FROM unnest($2::integer[]) AS reporter";
            let name = sqlx::query(name).bind(id).bind(reporters);
            name.execute(&mut *self.0).await?;
        }
        Ok(id)
    }

    /// A decision.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn decision(&mut self, id: i64) -> Result<Option<Decision>> {
        let find = sqlx::query_as(decisions!("WHERE id = $1::bigint::integer")).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The newest decisions, and how many there are in all.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn newest_decisions(&mut self, most: i64) -> Result<(Vec<Decision>, i64)> {
        let count = "SELECT count(*) FROM moderation_decisions";
        let count = sqlx::query_scalar(count).fetch_one(&mut *self.0).await?;
        let find = decisions!("ORDER BY created_at DESC, id DESC LIMIT $1");
        let find = sqlx::query_as(find).bind(most);
        Ok((find.fetch_all(&mut *self.0).await?, count))
    }

    /// Those who reported and weren't told yet, each with the number of what they are to be told.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn untold_reporters(&mut self, decision_id: i32) -> Result<Vec<(i32, Person)>> {
        #[derive(FromRow)]
        struct Untold {
            told_id: i32,
            #[sqlx(flatten)]
            person: Person,
        }
        let find = "SELECT r.id AS told_id, u.id, u.username, u.email, u.language, u.banned
            FROM moderation_decision_reporters r JOIN users u ON u.id = r.reporter_id
            WHERE r.decision_id = $1 AND r.email_status <> 'sent' ORDER BY r.id";
        let find = sqlx::query_as::<_, Untold>(find).bind(decision_id);
        let found = find.fetch_all(&mut *self.0).await?;
        let pair = |untold: Untold| (untold.told_id, untold.person);
        Ok(found.into_iter().map(pair).collect())
    }

    /// Writes down what became of the letter to the account's owner.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_statement(&mut self, decision_id: i32, outcome: Outcome) -> Result<()> {
        let note = "UPDATE moderation_decisions SET email_status = $2::mailstatus WHERE id = $1";
        let note = sqlx::query(note).bind(decision_id).bind(outcome.name());
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down what became of the letter to one of those who reported.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_told(
        &mut self,
        (decision_id, told_id): (i32, i32),
        outcome: Outcome,
    ) -> Result<()> {
        let note =
            "UPDATE moderation_decision_reporters SET email_status = $2::mailstatus WHERE id = $1";
        let note = sqlx::query(note).bind(told_id).bind(outcome.name());
        note.execute(&mut *self.0).await?;
        let count = "UPDATE moderation_decisions SET reporters_notified = (SELECT count(*)
                FROM moderation_decision_reporters WHERE decision_id = $1 AND email_status = 'sent')
            WHERE id = $1";
        let count = sqlx::query(count).bind(decision_id);
        count.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Ends the measures of this kind on an account, which starts the time their decisions are
    /// kept.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn end_measure(&mut self, user_id: i32, action: Action) -> Result<()> {
        let end = "UPDATE moderation_decisions SET measure_ended_at = $3
            WHERE user_id = $1 AND action = $2::moderationaction AND measure_ended_at IS NULL";
        let end = sqlx::query(end).bind(user_id).bind(action.name());
        end.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }

    /// The account, locked until the transaction ends.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_person(&mut self, id: i32) -> Result<Option<Person>> {
        let lock = "SELECT id, username, email, language, banned FROM users WHERE id = $1
            FOR UPDATE";
        let lock = sqlx::query_as(lock).bind(id);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }
}
