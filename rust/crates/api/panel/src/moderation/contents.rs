/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.531656
+ Revised: 	2026/12/26 01:26:05.172939
*/

//! Decisions on comments, reviews and profiles that somebody reported, or that a moderator found.

use renar_platform_database::Work;
use renar_platform_database::panel::{Action, Held, PanelRole, Person, Reason, Reported};

use super::ledger::Due;
use super::{Measure, Ruling, close, record};
use crate::acting::Acting;
use crate::pages::admins_only;
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::Stop;
use crate::target::{not_there, person};

/// Who decides, and what with.
pub struct Judge<'a> {
    /// Whoever decides.
    pub by: Acting<'a>,
    /// Why, and the facts.
    pub ruling: &'a Ruling,
    /// The account of a moderator, who does nothing to what somebody else with a role wrote. None
    /// for an admin and for the operator.
    pub moderator: Option<i32>,
}

/// The admin of a request, with what they decided there.
pub fn judge<'a>(visit: &'a Visit, admin: &'a Admin, ruling: &'a Ruling) -> Judge<'a> {
    Judge {
        by: visit.acting(admin),
        ruling,
        moderator: (admin.role != PanelRole::Admin).then_some(admin.user_id),
    }
}

const NO_COMMENT: &str = "Comment not found";

impl Judge<'_> {
    /// Writes down what is done with something somebody wrote. Those who reported it come back:
    /// they are the ones who are told.
    async fn decide(
        &self,
        work: &mut Work,
        (held, author, what): (&Held, &Person, Reported),
        (action, reason): (Action, Reason),
    ) -> Result<(Due, Vec<Person>), Stop> {
        let reporters = work.reporters_of(what, held.id).await?;
        let mut measure = Measure::on(author, (action, reason));
        // The facts are the moderator's word on what they judged, not on what fell with it.
        if reason != Reason::ParentRemoved {
            measure.details = &self.ruling.details;
        }
        measure.target_id = Some(held.id);
        measure.content = Some(&held.text);
        measure.reporters = &reporters;
        let due = record(work, self.by.who, &measure).await?;
        Ok((due, reporters))
    }

    /// Refuses a moderator what would take down something of somebody else with a role, with the
    /// answer they get when they try that directly.
    async fn spare_role_holders(&self, work: &mut Work, fallen: &[Held]) -> Result<(), Stop> {
        let Some(moderator) = self.moderator else {
            return Ok(());
        };
        let authors = fallen.iter().filter_map(|held| held.user_id);
        let others: Vec<i32> = authors.filter(|author| *author != moderator).collect();
        if work.roles_of(&others).await?.is_empty() {
            return Ok(());
        }
        let who = self.by.who;
        tracing::warn!("admin {who} refused: somebody with a role answered that comment");
        let root = self.by.app.settings.admin.root();
        Err(admins_only(root).map_or_else(|stop| stop, Stop::from))
    }

    /// Removes a comment and every reply beneath it; the author of each is told. Gives the id of
    /// the comment's author.
    ///
    /// # Errors
    ///
    /// When there is none, the reason doesn't fit, or a moderator would take down a reply of
    /// somebody else with a role.
    pub async fn remove_comment(&self, id: i64) -> Result<i32, Stop> {
        let mut work = self.by.app.database.begin().await?;
        let gone = || not_there(NO_COMMENT);
        let comment = work.hold_comment(id).await?.ok_or_else(gone)?;
        // A deleted account's placeholder has nothing to remove.
        let author_id = comment.user_id.ok_or_else(gone)?;
        let action = Action::CommentRemoved;
        let reason = self.ruling.reason(action)?;
        let replies = work.hold_replies(comment.id).await?;
        self.spare_role_holders(&mut work, &replies).await?;
        let mut due = Vec::new();
        let judged = std::iter::once((&comment, reason));
        let fallen = replies.iter().map(|reply| (reply, Reason::ParentRemoved));
        for (held, reason) in judged.chain(fallen) {
            let Some(author_id) = held.user_id else {
                continue;
            };
            let author = person(&mut work, author_id.into()).await?;
            let what = (held, &author, Reported::Comment);
            due.push(self.decide(&mut work, what, (action, reason)).await?.0);
        }
        work.delete_comment(comment.id.into()).await?;
        work.prune_placeholders(comment.parent_id).await?;
        close(self.by.app, work, due).await?;
        let who = self.by.who;
        tracing::info!("admin={who} deleted comment id={id} author id={author_id}");
        Ok(author_id)
    }

    /// Removes a review. Gives the id of its author.
    ///
    /// # Errors
    ///
    /// When there is none, or the reason doesn't fit.
    pub async fn remove_review(&self, id: i64) -> Result<i32, Stop> {
        let mut work = self.by.app.database.begin().await?;
        let gone = || not_there("Review not found");
        let review = work.hold_review(id).await?.ok_or_else(gone)?;
        let action = Action::ReviewRemoved;
        let reason = self.ruling.reason(action)?;
        let author_id = review.user_id.ok_or_else(gone)?;
        let author = person(&mut work, author_id.into()).await?;
        let what = (&review, &author, Reported::Review);
        let (due, _) = self.decide(&mut work, what, (action, reason)).await?;
        work.remove_review(review.id).await?;
        close(self.by.app, work, vec![due]).await?;
        let who = self.by.who;
        tracing::info!("admin={who} deleted review id={id} author id={author_id}");
        Ok(author_id)
    }

    /// Keeps a comment and tells whoever reported it so. Gives how many they were.
    ///
    /// # Errors
    ///
    /// When it has no reports, or the reason doesn't fit.
    pub async fn clear_comment(&self, id: i64) -> Result<usize, Stop> {
        let mut work = self.by.app.database.begin().await?;
        let comment = work.hold_comment(id).await?;
        let comment = comment.ok_or_else(|| not_there(NO_COMMENT))?;
        let none = "This comment has no reports";
        let author_id = comment.user_id.ok_or_else(|| not_there(none))?;
        let author = person(&mut work, author_id.into()).await?;
        let what = (&comment, &author, Reported::Comment);
        let action = Action::CommentReportDismissed;
        let told = self.dismiss(work, what, (action, none)).await?;
        let who = self.by.who;
        tracing::info!("admin={who} dismissed {told} report(s) on comment id={id}");
        Ok(told)
    }

    /// Keeps a review and tells whoever reported it so. Gives how many they were.
    ///
    /// # Errors
    ///
    /// When it has no reports, or the reason doesn't fit.
    pub async fn clear_review(&self, id: i64) -> Result<usize, Stop> {
        let mut work = self.by.app.database.begin().await?;
        let gone = || not_there("Review not found");
        let review = work.hold_review(id).await?.ok_or_else(gone)?;
        let author_id = review.user_id.ok_or_else(gone)?;
        let author = person(&mut work, author_id.into()).await?;
        let what = (&review, &author, Reported::Review);
        let action = Action::ReviewReportDismissed;
        let none = "This review has no reports";
        let told = self.dismiss(work, what, (action, none)).await?;
        let who = self.by.who;
        tracing::info!("admin={who} dismissed {told} report(s) on review id={id}");
        Ok(told)
    }

    async fn dismiss(
        &self,
        mut work: Work,
        (held, author, what): (&Held, &Person, Reported),
        (action, none): (Action, &'static str),
    ) -> Result<usize, Stop> {
        let has_reports = !work.reporters_of(what, held.id).await?.is_empty();
        // The Python server looks at the reason first for a review, and last for a comment.
        if !has_reports && what == Reported::Comment {
            return Err(not_there(none));
        }
        let reason = self.ruling.reason(action)?;
        if !has_reports {
            return Err(not_there(none));
        }
        let of = (held, author, what);
        let (due, told) = self.decide(&mut work, of, (action, reason)).await?;
        work.clear_reports((what, held.id), &told).await?;
        close(self.by.app, work, vec![due]).await?;
        Ok(told.len())
    }

    /// Keeps a profile as it is and tells whoever reported it so. Gives how many they were.
    ///
    /// # Errors
    ///
    /// When it has no reports, or the reason doesn't fit.
    pub async fn clear_profile(&self, id: i64) -> Result<usize, Stop> {
        let mut work = self.by.app.database.begin().await?;
        let none = || not_there("This user has no reports");
        let id = work.person(id).await?.ok_or_else(none)?.id;
        let user = work.lock_person(id).await?.ok_or_else(none)?;
        let reporters = work.reporters_of(Reported::Profile, user.id).await?;
        if reporters.is_empty() {
            return Err(none());
        }
        let action = Action::ProfileReportDismissed;
        let mut measure = Measure::on(&user, (action, self.ruling.reason(action)?));
        measure.details = &self.ruling.details;
        measure.reporters = &reporters;
        let due = record(&mut work, self.by.who, &measure).await?;
        let profile = (Reported::Profile, user.id);
        work.clear_reports(profile, &reporters).await?;
        close(self.by.app, work, vec![due]).await?;
        let (who, told) = (self.by.who, reporters.len());
        tracing::info!("admin={who} dismissed {told} report(s) on user id={id}");
        Ok(told)
    }
}
