/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.734884
+ Revised: 	2026/12/28 04:21:22.996472
*/

//! The lists. One goes into the account's list of its name, the one made at the same moment if
//! there are several, and adds the titles it lacks. Otherwise it is made, with its dates.

use std::collections::HashSet;

use renar_platform_database::Work;
use serde_json::Value;

use super::Import;
use crate::limits::MOST_IN_LIST;
use crate::lists::fill;
use crate::refusal::Refusal;
use crate::rows::Rows;
use crate::tally::Tally;
use crate::values::{Row, list_name, rows, written};

const TOO_MANY: &str = "items past the most a list holds";

/// The import of the lists while it runs.
struct Lists<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    /// The lists that a list of this file went into: no other one does.
    filled: HashSet<i32>,
}

impl Lists<'_, '_> {
    fn skip_items(&mut self, reason: &str, count: usize) {
        self.dropped.drop_some(reason, count);
        self.import.summary.list_items_skipped += count;
    }

    /// The titles a list names, each once. Each is stored by itself, so none is held while the
    /// next one's catalogue is asked.
    async fn titles(&mut self, mut items: Vec<Row>) -> Result<Vec<i32>, Refusal> {
        self.skip_items(TOO_MANY, items.len().saturating_sub(MOST_IN_LIST));
        items.truncate(MOST_IN_LIST);
        let left = &mut self.import.listed_left;
        let kept = items.len().min(*left);
        *left -= kept;
        self.skip_items(
            "items past the most the lists of one import hold",
            items.len() - kept,
        );
        items.truncate(kept);
        let (mut titles, mut unusable) = (Vec::new(), 0);
        for item in items {
            let named = self.import.named_title(&item, &mut self.dropped).await?;
            let Some(prepared) = named else {
                unusable += 1;
                continue;
            };
            let mut work = self.import.begin().await?;
            let title = prepared.title(&mut work).await?.id;
            work.commit().await?;
            if !titles.contains(&title) {
                titles.push(title);
            }
        }
        self.skip_items("items without a usable title", unusable);
        Ok(titles)
    }

    /// The list a list of the file goes into.
    async fn target(&mut self, work: &mut Work, (name, row): (&str, &Row)) -> Result<i32, Refusal> {
        let dates = written(row);
        let mut same = work.lists_named(self.import.user, name).await?;
        same.retain(|list| !self.filled.contains(&list.id));
        let of_that_moment = same.iter().find(|list| Some(list.created_at) == dates.0);
        if let Some(list) = of_that_moment.or(same.first()) {
            return Ok(list.id);
        }
        let list = work.restore_list((self.import.user, name), dates).await?;
        self.import.summary.lists += 1;
        Ok(list)
    }

    async fn import(&mut self, row: &Row) -> Result<(), Refusal> {
        let name = row.get("name").and_then(Value::as_str);
        let name = list_name(name.unwrap_or_default());
        if name.is_empty() {
            self.dropped.drop_one("lists without a name");
            self.import.summary.lists_skipped += 1;
            return Ok(());
        }
        // Before the list is held: a catalogue may take its time, and its owner's own additions
        // must not wait for that.
        let titles = self.titles(rows(row.get("items"))).await?;
        let mut work = self.import.begin().await?;
        let list = self.target(&mut work, (&name, row)).await?;
        if !work.lock_list(list).await? {
            tracing::info!("list id={list} was deleted during the import");
            self.skip_items("items of a list deleted during the import", titles.len());
            return Ok(());
        }
        self.filled.insert(list);
        let filled = fill(&mut work, (list, &titles)).await?;
        work.commit().await?;
        self.import.summary.list_items += filled.added;
        self.skip_items(TOO_MANY, filled.too_many);
        self.skip_items(
            "items whose title was deleted during the import",
            filled.gone,
        );
        Ok(())
    }
}

/// Restores the lists.
pub async fn restore(import: &mut Import<'_>, rows: &mut Rows) -> Result<(), Refusal> {
    import.reporter.stage("Importing lists", rows.count());
    let mut lists = Lists {
        import,
        dropped: Tally::default(),
        filled: HashSet::new(),
    };
    let mut done = 0;
    while let Some(row) = rows.read()? {
        lists.import(&row).await?;
        done += 1;
        lists.import.reporter.done(done);
    }
    lists.dropped.log(lists.import.user, "lists");
    Ok(())
}
