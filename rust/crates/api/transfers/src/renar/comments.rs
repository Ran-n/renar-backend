/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.564716
+ Revised: 	2026/12/28 13:19:16.530649
*/

//! The comments, those that start a thread first and then the answers beneath them. An answer to
//! someone else's comment is left out: that comment isn't in the file, and to put the answer
//! anywhere else would have it say what it never did.
//!
//! They are written some hundreds at a time, so that nobody waits long for what they are about. An
//! import that fails keeps those before, and the next one of the same file adds the rest. The titles
//! are made ready before that: no catalogue is waited for with a transaction open.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;
use renar_platform_database::Work;
use renar_platform_database::social::ThreadRoot;
use renar_platform_database::transfers::RestoredComment;
use serde_json::Value;

use super::Import;
use super::refs::TitleRef;
use crate::importing::require_active;
use crate::limits::COMMENTS_AT_ONCE;
use crate::refusal::Refusal;
use crate::rows::Rows;
use crate::tally::Tally;
use crate::threads::{Fate, Settled, Threads, Written, answered};
use crate::values::{LONGEST_COMMENT, Row, episode, is_given, past, season, text, title_name};

/// A comment that starts a thread.
struct Root {
    id: String,
    title: i32,
    episode: Option<(i32, i32)>,
    text: String,
    at: DateTime<Utc>,
}

/// One that answers another. Only what is needed of it is kept, since every one waits in memory.
struct Reply {
    id: String,
    text: String,
    at: Option<DateTime<Utc>>,
}

/// The import of the comments while it runs.
struct Comments<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    threads: Threads<Reply>,
    done: usize,
    /// The new ones of the transaction that is open.
    written: usize,
}

/// What a comment is called by those that answer it: a number or a text, told apart.
fn id(value: Option<&Value>) -> Option<String> {
    let value = value?;
    let is_usable = value.is_string() || value.is_i64() || value.is_u64();
    is_usable.then(|| value.to_string())
}

/// The episode a comment is about, none for the whole title. An error when it can't be about what
/// it says: only a series has episodes, and the season and the episode are given together.
fn scope(row: &Row) -> Result<Option<(i32, i32)>, ()> {
    let given = (row.get("season"), row.get("episode"));
    let kind = TitleRef::of(row).ok_or(())?.kind;
    if !is_given(given.0) && !is_given(given.1) {
        return Ok(None);
    }
    let numbers = season(given.0).zip(episode(given.1));
    numbers.filter(|_| kind == Kind::Series).map(Some).ok_or(())
}

impl Comments<'_, '_> {
    fn tick(&mut self) {
        self.done += 1;
        if self.done.is_multiple_of(100) {
            self.import.reporter.done(self.done);
        }
    }

    fn skip(&mut self, reason: &str, count: usize) {
        self.dropped.drop_some(reason, count);
        self.import.summary.comments_skipped += count;
    }

    /// Leaves a comment out for its own content, and with it whatever answers it.
    fn skip_one(&mut self, id: String, reason: &str) {
        self.threads.settle(id, Settled::Skipped);
        self.skip(reason, 1);
    }

    /// When it was written. One without a date that can be read is kept with the import's own, and
    /// so is one still to come, which would stay above everybody's until then.
    fn written_at(&mut self, at: Option<DateTime<Utc>>) -> DateTime<Utc> {
        at.unwrap_or_else(|| {
            let reason = "comments with an unreadable or future date, kept with the import time";
            self.dropped.drop_one(reason);
            Utc::now()
        })
    }

    /// Reads the comments that start a thread, with their titles.
    async fn roots(&mut self, rows: &mut Rows) -> Result<Vec<Root>, Refusal> {
        let mut roots = Vec::new();
        while let Some(row) = rows.read()? {
            let Some(id) = id(row.get("id")) else {
                self.skip("comments with an id that isn't a number or text", 1);
                continue;
            };
            if !is_given(row.get("parent_id")) {
                self.tick();
                roots.extend(self.root(&row, id).await?);
            }
        }
        Ok(roots)
    }

    async fn root(&mut self, row: &Row, id: String) -> Result<Option<Root>, Refusal> {
        let text = text(row.get("text"), LONGEST_COMMENT);
        let is_sound = !text.is_empty() && !title_name(row.get("title")).is_empty();
        let unusable = "comments without a usable title, text or episode";
        let Some(episode) = scope(row).ok().filter(|_| is_sound) else {
            self.skip_one(id, unusable);
            return Ok(None);
        };
        let named = self.import.named_title(row, &mut self.dropped).await?;
        let Some(prepared) = named else {
            self.skip_one(id, unusable);
            return Ok(None);
        };
        let mut work = self.import.begin().await?;
        let title = prepared.title(&mut work).await?.id;
        work.commit().await?;
        Ok(Some(Root {
            id,
            title,
            episode,
            text,
            at: self.written_at(past(row.get("created_at"))),
        }))
    }

    /// Reads the answers, which then wait for what they answer.
    fn replies(&mut self, rows: &mut Rows) -> Result<(), Refusal> {
        while let Some(row) = rows.read()? {
            let parent = row.get("parent_id").filter(|parent| !parent.is_null());
            let Some((own, parent)) = id(row.get("id")).zip(parent) else {
                continue;
            };
            self.tick();
            let Some(parent) = id(Some(parent)) else {
                let reason = "replies to a comment with an id that isn't a number or text";
                self.skip_one(own, reason);
                continue;
            };
            let reply = Reply {
                id: own,
                text: text(row.get("text"), LONGEST_COMMENT),
                at: past(row.get("created_at")),
            };
            self.threads.wait(parent, reply);
        }
        Ok(())
    }

    /// Writes one down unless it is there already.
    async fn write(
        &mut self,
        work: &mut Work,
        (place, text, at): (ThreadRoot, &str, DateTime<Utc>),
    ) -> Result<i32, Refusal> {
        let comment = RestoredComment {
            user_id: self.import.user,
            place,
            text,
            at,
        };
        let (id, is_new) = work.restore_comment(&comment).await?;
        self.written += usize::from(is_new);
        Ok(id)
    }

    async fn keep(&mut self, mut work: Work) -> Result<(), Refusal> {
        // Many may have taken a while, and everybody reads them.
        require_active(&mut work, self.import.user).await?;
        work.commit().await?;
        self.import.summary.comments += std::mem::take(&mut self.written);
        Ok(())
    }

    /// Writes one that starts a thread. `there` are the titles that are held.
    async fn write_root(
        &mut self,
        work: &mut Work,
        (root, there): (Root, &HashSet<i32>),
    ) -> Result<(), Refusal> {
        if !there.contains(&root.title) {
            self.skip_one(
                root.id,
                "comments whose title was deleted during the import",
            );
            return Ok(());
        }
        let place = ThreadRoot::Starts {
            title_id: root.title,
            episode: root.episode,
        };
        let id = self.write(work, (place, &root.text, root.at)).await?;
        let written = Written { id, depth: 0 };
        self.threads.settle(root.id, Settled::Written(written));
        Ok(())
    }

    /// Writes one answer, or leaves it out with what it answers. `there` are the comments that are held.
    /// Gives its id in the file.
    async fn write_reply(
        &mut self,
        work: &mut Work,
        ((reply, fate), there): ((Reply, Fate), &HashSet<i32>),
    ) -> Result<String, Refusal> {
        let own = reply.id.clone();
        let parent = match fate {
            Fate::Orphaned => {
                self.skip_one(reply.id, "replies to a comment that was skipped");
                return Ok(own);
            }
            Fate::Beneath(_) if reply.text.is_empty() => {
                self.skip_one(reply.id, "replies without text");
                return Ok(own);
            }
            Fate::TooDeep => {
                self.threads.settle(reply.id, Settled::TooDeep);
                self.skip("replies nested deeper than a thread shows", 1);
                return Ok(own);
            }
            Fate::Beneath(parent) => parent,
        };
        if !there.contains(&parent.id) {
            let reason = "replies to a comment deleted during the import";
            self.skip_one(reply.id, reason);
            return Ok(own);
        }
        let at = self.written_at(reply.at);
        let place = ThreadRoot::Answers(parent.id.into());
        let id = self.write(work, (place, &reply.text, at)).await?;
        let written = Written {
            id,
            depth: parent.depth + 1,
        };
        self.threads.settle(reply.id, Settled::Written(written));
        Ok(own)
    }

    /// Writes those that start a thread. Their titles are held together, by number: the clean-up of
    /// titles takes them so, and the file has them in any order.
    async fn write_roots(&mut self, roots: Vec<Root>) -> Result<(), Refusal> {
        let mut roots = roots.into_iter();
        loop {
            let some: Vec<Root> = roots.by_ref().take(COMMENTS_AT_ONCE).collect();
            if some.is_empty() {
                return Ok(());
            }
            let titles: Vec<i32> = some.iter().map(|root| root.title).collect();
            let mut work = self.import.begin().await?;
            let there = work.hold_titles(&titles).await?.into_iter().collect();
            for root in some {
                self.write_root(&mut work, (root, &there)).await?;
            }
            self.keep(work).await?;
        }
    }

    /// Writes the answers. What some hundreds of them answer is held together, by number: whoever deletes a
    /// thread takes it so, and the file has its threads in any order.
    async fn write_replies(&mut self) -> Result<(), Refusal> {
        let mut ready = self.threads.ready();
        loop {
            let some = self.threads.next(&mut ready, COMMENTS_AT_ONCE);
            if some.is_empty() {
                return Ok(());
            }
            let mut work = self.import.begin().await?;
            let there = work.hold_answered(&answered(&some)).await?;
            let there = there.into_iter().collect();
            for reply in some {
                ready.push_back(self.write_reply(&mut work, (reply, &there)).await?);
            }
            self.keep(work).await?;
        }
    }

    async fn write_all(&mut self, roots: Vec<Root>) -> Result<(), Refusal> {
        self.write_roots(roots).await?;
        self.write_replies().await?;
        let left = self.threads.left();
        self.skip("replies to a comment outside the export", left);
        Ok(())
    }
}

/// Restores the comments.
pub async fn restore(import: &mut Import<'_>, rows: &mut Rows) -> Result<(), Refusal> {
    import.reporter.stage("Importing comments", rows.count());
    let mut comments = Comments {
        import,
        dropped: Tally::default(),
        threads: Threads::default(),
        done: 0,
        written: 0,
    };
    let roots = comments.roots(rows).await?;
    rows.rewind()?;
    comments.replies(rows)?;
    comments.write_all(roots).await?;
    comments.dropped.log(comments.import.user, "comments");
    Ok(())
}
