/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.520646
+ Revised: 	2026/12/28 13:19:16.939833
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
use crate::limits::COMMENTS_AT_ONCE;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::threads::{Fate, Settled, Threads, Written, answered};

/// The import of the comments while it runs.
struct Comments<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    threads: Threads<Comment>,
    /// The title of each entry of the account.
    titles: HashMap<i32, i32>,
    /// How many were gone through.
    done: usize,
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

    /// The title a comment that starts a thread is about, and the episode.
    fn about(&self, on: &On) -> Option<(i32, Option<(i32, i32)>)> {
        let (entry, episode) = match on {
            On::Series(series, episode) => (self.import.series.get(series).copied(), *episode),
            On::Film(key) => (self.import.films.named(key), None),
            On::Unknown => return None,
        };
        Some((self.titles.get(&entry?).copied()?, episode))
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

    async fn keep(&mut self, mut work: Work) -> Result<(), Refusal> {
        // Many may have taken a while, and everybody reads them.
        require_active(&mut work, self.import.user).await?;
        work.commit().await?;
        self.import.summary.comments += std::mem::take(&mut self.written);
        Ok(())
    }

    /// Says how far it is after so many more.
    fn tick(&mut self, count: usize) {
        self.done += count;
        self.import.reporter.done(self.done);
    }

    /// Writes the comments that start a thread. The others wait.
    async fn roots(&mut self, comments: Vec<Comment>) -> Result<(), Refusal> {
        let mut roots = Vec::new();
        for comment in comments {
            match comment.parent.clone() {
                Some(parent) => self.threads.wait(parent, comment),
                None => roots.push(comment),
            }
        }
        let mut roots = roots.into_iter();
        loop {
            let some: Vec<Comment> = roots.by_ref().take(COMMENTS_AT_ONCE).collect();
            if some.is_empty() {
                return Ok(());
            }
            self.some_roots(some).await?;
        }
    }

    /// Writes some of them. Their titles are held together, by number: the clean-up of titles takes them so,
    /// and the file has them in any order.
    async fn some_roots(&mut self, roots: Vec<Comment>) -> Result<(), Refusal> {
        let count = roots.len();
        let titles = roots.iter().filter_map(|root| self.about(&root.on));
        let titles: Vec<i32> = titles.map(|(title, _)| title).collect();
        let mut work = self.import.begin().await?;
        let there: HashSet<i32> = work.hold_titles(&titles).await?.into_iter().collect();
        for comment in roots {
            let about = self.about(&comment.on);
            let about = about.filter(|(title, _)| there.contains(title));
            let Some((title_id, episode)) = about.filter(|_| !comment.text.is_empty()) else {
                self.settle(comment.id, Settled::Skipped);
                continue;
            };
            let place = ThreadRoot::Starts { title_id, episode };
            self.write(&mut work, (place, 0, comment)).await?;
        }
        self.keep(work).await?;
        self.tick(count);
        Ok(())
    }

    /// Writes an answer where it goes, if it goes anywhere. `there` are the comments that are held.
    async fn answer(
        &mut self,
        work: &mut Work,
        ((answer, fate), there): ((Comment, Fate), &HashSet<i32>),
    ) -> Result<(), Refusal> {
        match fate {
            Fate::Beneath(above) if !answer.text.is_empty() && there.contains(&above.id) => {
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

    /// Writes the answers. What some hundreds of them answer is held together, by number, as whoever deletes a
    /// thread takes it.
    async fn answers(&mut self) -> Result<(), Refusal> {
        let mut ready = self.threads.ready();
        loop {
            let some = self.threads.next(&mut ready, COMMENTS_AT_ONCE);
            if some.is_empty() {
                break;
            }
            let count = some.len();
            let mut work = self.import.begin().await?;
            let there = work.hold_answered(&answered(&some)).await?;
            let there = there.into_iter().collect();
            for answer in some {
                ready.extend(answer.0.id.clone());
                self.answer(&mut work, (answer, &there)).await?;
            }
            self.keep(work).await?;
            self.tick(count);
        }
        self.import.summary.comments_skipped += self.threads.left();
        Ok(())
    }
}

/// Imports the comments, some hundreds at a time. Those before a failure are kept, and the next import
/// of the same file adds the rest.
pub async fn import(import: &mut Import<'_>, comments: Vec<Comment>) -> Result<(), Refusal> {
    import.reporter.stage("Importing comments", comments.len());
    let entries = import.begin().await?.library_index(import.user).await?;
    let titles = entries.iter().map(|entry| (entry.entry_id, entry.title_id));
    let mut comments_of = Comments {
        import,
        dropped: Tally::default(),
        threads: Threads::default(),
        titles: titles.collect(),
        done: 0,
        written: 0,
    };
    comments_of.roots(comments).await?;
    comments_of.answers().await?;
    comments_of.dropped.log(comments_of.import.user, "comments");
    Ok(())
}
