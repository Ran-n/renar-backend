/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.520646
+ Revised: 	2026/12/27 23:59:19.466086
*/

//! The comments of an export, which are only its owner's. An answer to someone else's is left
//! out: that one isn't in the file, and the answer by itself would seem to be about the title.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use renar_platform_database::Work;
use renar_platform_database::social::ThreadRoot;
use renar_platform_database::transfers::RestoredComment;

use super::Import;
use super::export::{Comment, On};
use crate::importing::require_active;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::threads::{Fate, Settled, Threads, Written};

/// The import of the comments while it runs.
struct Comments<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    threads: Threads<Comment>,
    /// The title of each entry of the account, as long as both are there.
    titles: HashMap<i32, i32>,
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

    /// Where a comment that starts a thread goes.
    fn root(&self, on: &On) -> Option<ThreadRoot> {
        let (entry, episode) = match on {
            On::Series(series, episode) => (self.import.series.get(series)?, *episode),
            On::Film(key) => (self.import.films.get(key)?, None),
            On::Unknown => return None,
        };
        let title_id = *self.titles.get(entry)?;
        Some(ThreadRoot::Starts { title_id, episode })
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
        self.import.summary.comments += usize::from(is_new);
        self.settle(comment.id, Settled::Written(Written { id, depth }));
        Ok(())
    }

    /// Writes the comments that start a thread. The others wait.
    async fn roots(&mut self, work: &mut Work, comments: Vec<Comment>) -> Result<(), Refusal> {
        for (place, comment) in comments.into_iter().enumerate() {
            if (place + 1) % 100 == 0 {
                self.import.reporter.done(place + 1);
            }
            if let Some(parent) = comment.parent.clone() {
                self.threads.wait(parent, comment);
                continue;
            }
            match self.root(&comment.on).filter(|_| !comment.text.is_empty()) {
                Some(root) => self.write(work, (root, 0, comment)).await?,
                None => self.settle(comment.id, Settled::Skipped),
            }
        }
        Ok(())
    }

    /// Writes an answer where it goes, if it goes anywhere.
    async fn answer(
        &mut self,
        work: &mut Work,
        (answer, fate): (Comment, Fate),
    ) -> Result<(), Refusal> {
        match fate {
            Fate::Beneath(above) if !answer.text.is_empty() => {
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

    async fn answers(&mut self, work: &mut Work) -> Result<(), Refusal> {
        let mut ready = self.threads.ready();
        while let Some(parent) = ready.pop_front() {
            let (fate, answers) = self.threads.answers(&parent);
            for answer in answers {
                ready.extend(answer.id.clone());
                self.answer(work, (answer, fate)).await?;
            }
        }
        self.import.summary.comments_skipped += self.threads.left();
        Ok(())
    }
}

/// Imports the comments, all of them or, if that fails, none.
pub async fn import(import: &mut Import<'_>, comments: Vec<Comment>) -> Result<(), Refusal> {
    import.reporter.stage("Importing comments", comments.len());
    let mut work = import.begin().await?;
    let entries = work.library_index(import.user).await?;
    let titles: Vec<i32> = entries.iter().map(|entry| entry.title_id).collect();
    let held: HashSet<i32> = work.hold_titles(&titles).await?.into_iter().collect();
    let titles = entries.iter().map(|entry| (entry.entry_id, entry.title_id));
    let mut comments_of = Comments {
        import,
        dropped: Tally::default(),
        threads: Threads::default(),
        titles: titles.filter(|(_, title)| held.contains(title)).collect(),
    };
    comments_of.roots(&mut work, comments).await?;
    comments_of.answers(&mut work).await?;
    // Many may have taken a while, and everybody reads them.
    require_active(&mut work, comments_of.import.user).await?;
    work.commit().await?;
    comments_of.dropped.log(comments_of.import.user, "comments");
    Ok(())
}
