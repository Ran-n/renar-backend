/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.520646
+ Revised: 	2026/12/28 04:21:23.552045
*/

//! The comments of an export, which are only its owner's. An answer to someone else's is left
//! out: that one isn't in the file, and the answer by itself would seem to be about the title.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use renar_platform_database::Work;
use renar_platform_database::social::ThreadRoot;
use renar_platform_database::transfers::RestoredComment;

use super::Import;
use super::export::{Comment, On};
use crate::importing::require_active;
use crate::limits::COMMENTS_AT_ONCE;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::threads::{Fate, Settled, Threads, Written};

/// The import of the comments while it runs.
struct Comments<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    threads: Threads<Comment>,
    /// The title of each entry of the account.
    titles: HashMap<i32, i32>,
    /// How many were gone through.
    count: usize,
    /// The new ones of the transaction that is open.
    written: usize,
}

impl Comments<'_, '_> {
    /// Notes what became of a comment, for those that answer it.
    fn settle(&mut self, id: Option<String>, settled: Settled) {
        if let Some(id) = id {
            self.threads.settle(id, settled);
        }
        if !matches!(settled, Settled::Written(_)) {
            self.import.summary.comments_skipped += 1;
        }
    }

    /// Where a comment that starts a thread goes, held.
    async fn root(&self, work: &mut Work, on: &On) -> Result<Option<ThreadRoot>, Refusal> {
        let (entry, episode) = match on {
            On::Series(series, episode) => (self.import.series.get(series), *episode),
            On::Film(key) => (self.import.films.get(key), None),
            On::Unknown => return Ok(None),
        };
        let Some(title_id) = entry.and_then(|entry| self.titles.get(entry)).copied() else {
            return Ok(None);
        };
        let is_there = !work.hold_titles(&[title_id]).await?.is_empty();
        Ok(is_there.then_some(ThreadRoot::Starts { title_id, episode }))
    }

    /// Writes one down unless it is there already.
    async fn write(
        &mut self,
        work: &mut Work,
        (place, depth, comment): (ThreadRoot, usize, Comment),
    ) -> Result<(), Refusal> {
        let at: DateTime<Utc> = comment.at.unwrap_or_else(Utc::now);
        let (id, is_new) = work
            .restore_comment(&RestoredComment {
                user_id: self.import.user,
                place,
                text: &comment.text,
                at,
            })
            .await?;
        self.written += usize::from(is_new);
        self.settle(comment.id, Settled::Written(Written { id, depth }));
        Ok(())
    }

    /// Keeps what was written so far once it is many, and goes on in another transaction.
    async fn keep_many(&mut self, work: Work) -> Result<Work, Refusal> {
        self.count += 1;
        if !self.count.is_multiple_of(COMMENTS_AT_ONCE) {
            return Ok(work);
        }
        self.keep(work).await?;
        self.import.begin().await
    }

    async fn keep(&mut self, mut work: Work) -> Result<(), Refusal> {
        // Many may have taken a while, and everybody reads them.
        require_active(&mut work, self.import.user).await?;
        work.commit().await?;
        self.import.summary.comments += std::mem::take(&mut self.written);
        Ok(())
    }

    /// Writes the comments that start a thread. The others wait.
    async fn roots(&mut self, mut work: Work, comments: Vec<Comment>) -> Result<Work, Refusal> {
        for (place, comment) in comments.into_iter().enumerate() {
            if (place + 1) % 100 == 0 {
                self.import.reporter.done(place + 1);
            }
            if let Some(parent) = comment.parent.clone() {
                self.threads.wait(parent, comment);
                continue;
            }
            let root = self.root(&mut work, &comment.on).await?;
            match root.filter(|_| !comment.text.is_empty()) {
                Some(root) => self.write(&mut work, (root, 0, comment)).await?,
                None => self.settle(comment.id, Settled::Skipped),
            }
            work = self.keep_many(work).await?;
        }
        Ok(work)
    }

    /// Writes an answer where it goes, if it goes anywhere.
    async fn answer(
        &mut self,
        work: &mut Work,
        (answer, fate): (Comment, Fate),
    ) -> Result<(), Refusal> {
        match fate {
            Fate::Beneath(above)
                if !answer.text.is_empty() && work.hold_answered(above.id).await? =>
            {
                let place = ThreadRoot::Answers(above.id.into());
                self.write(work, (place, above.depth + 1, answer)).await?;
            }
            Fate::TooDeep => {
                self.dropped
                    .drop_one("replies nested deeper than a thread shows");
                self.settle(answer.id, Settled::TooDeep);
            }
            Fate::Beneath(_) | Fate::Orphaned => self.settle(answer.id, Settled::Skipped),
        }
        Ok(())
    }

    async fn answers(&mut self, mut work: Work) -> Result<Work, Refusal> {
        let mut ready = self.threads.ready();
        while let Some(parent) = ready.pop_front() {
            let (fate, answers) = self.threads.answers(&parent);
            for answer in answers {
                ready.extend(answer.id.clone());
                self.answer(&mut work, (answer, fate)).await?;
                work = self.keep_many(work).await?;
            }
        }
        self.import.summary.comments_skipped += self.threads.left();
        Ok(work)
    }
}

/// Imports the comments, some hundreds at a time. Those before a failure are kept, and the next import
/// of the same file adds the rest.
pub async fn import(import: &mut Import<'_>, comments: Vec<Comment>) -> Result<(), Refusal> {
    import.reporter.stage("Importing comments", comments.len());
    let mut work = import.begin().await?;
    let entries = work.library_index(import.user).await?;
    let titles = entries.iter().map(|entry| (entry.entry_id, entry.title_id));
    let mut comments_of = Comments {
        import,
        dropped: Tally::default(),
        threads: Threads::default(),
        titles: titles.collect(),
        count: 0,
        written: 0,
    };
    let work = comments_of.roots(work, comments).await?;
    let work = comments_of.answers(work).await?;
    comments_of.keep(work).await?;
    comments_of.dropped.log(comments_of.import.user, "comments");
    Ok(())
}
