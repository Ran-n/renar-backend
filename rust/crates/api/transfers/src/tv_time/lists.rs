/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.858196
+ Revised: 	2026/12/28 13:19:17.275817
*/

//! The lists of an export. One goes into the account's list of its name, or a new one. What is in
//! a list needn't be followed: a title nobody here has is stored, and no entry is made for it.

use std::collections::HashMap;

use renar_api_shared::patiently;
use renar_model_titles::{Kind, title_key};
use renar_platform_database::{Adopts, TitleSpec, Work};

use super::Import;
use super::export::{Item, List};
use crate::lists::fill;
use crate::refusal::Refusal;
use crate::values::title_cell;

/// The titles of what lists have, each looked up once.
struct Titles {
    /// The title of each entry of the account.
    of_entries: HashMap<i32, i32>,
    series: HashMap<i32, Option<i32>>,
    /// By the key of the name and the year.
    films: HashMap<(String, Option<String>), Option<i32>>,
}

impl Import<'_> {
    async fn store_title(&self, spec: TitleSpec) -> Result<Option<i32>, Refusal> {
        if spec.title.is_empty() {
            return Ok(None);
        }
        let mut work = self.begin().await?;
        let title = work.find_or_create_title(&spec).await?;
        work.commit().await?;
        Ok(Some(title.id))
    }

    /// The title of a series that isn't among those of the export.
    async fn listed_series(&self, tvdb_id: i32) -> Result<Option<i32>, Refusal> {
        let catalogue = self.catalogue();
        let bare = TitleSpec {
            kind: Kind::Series,
            tvdb_id: Some(tvdb_id),
            ..TitleSpec::default()
        };
        let spec = if let Some(found) = catalogue.numbered(tvdb_id).await {
            let has_name = !found.name.is_empty();
            TitleSpec {
                tmdb_id: Some(found.tmdb_id),
                title: if has_name {
                    found.name
                } else {
                    format!("Show {tvdb_id}")
                },
                ..bare
            }
        } else {
            let series = self.app.catalogues.tvdb.series(tvdb_id).await;
            TitleSpec {
                title: title_cell(series.and_then(|series| series.name).as_deref()),
                ..bare
            }
        };
        if spec.title.is_empty() {
            return Ok(None);
        }
        let (title, gone) = patiently(|| self.store_numbered(&spec)).await?;
        self.app.drop_pictures(gone).await;
        Ok(Some(title))
    }

    /// Stores a title that may have either number, in a transaction that gives way. Gives the pictures
    /// that nothing shows after it, too.
    async fn store_numbered(&self, spec: &TitleSpec) -> Result<(i32, Vec<i32>), Refusal> {
        let mut work = self.begin_giving_way().await?;
        // Only the film catalogue ties the two numbers here, never a name in the file.
        let whose = (self.user, Adopts::Anyones);
        let (title, gone) = work.title_for(whose, spec).await?;
        work.commit().await?;
        Ok((title.id, gone))
    }

    /// The same of a film.
    async fn listed_film(&self, name: &str, year: Option<&str>) -> Result<Option<i32>, Refusal> {
        let spec = match self.catalogue().film_named(name, year).await {
            Some(found) => TitleSpec {
                kind: found.kind,
                tmdb_id: Some(found.tmdb_id),
                title: if found.name.is_empty() {
                    name.to_owned()
                } else {
                    found.name
                },
                ..TitleSpec::default()
            },
            None => TitleSpec {
                kind: Kind::Film,
                title: name.to_owned(),
                ..TitleSpec::default()
            },
        };
        self.store_title(spec).await
    }

    async fn title_of(&self, item: &Item, titles: &mut Titles) -> Result<Option<i32>, Refusal> {
        match item {
            Item::Series(id) => {
                if let Some(known) = titles.series.get(id) {
                    return Ok(*known);
                }
                let title = match self.series.get(id) {
                    Some(entry) => titles.of_entries.get(entry).copied(),
                    None => self.listed_series(*id).await?,
                };
                titles.series.insert(*id, title);
                Ok(title)
            }
            Item::Film(name, year) => {
                let key = (title_key(name), year.clone());
                if let Some(known) = titles.films.get(&key) {
                    return Ok(*known);
                }
                let title = match self.films.of(&key) {
                    Some(entry) => titles.of_entries.get(&entry).copied(),
                    None => self.listed_film(name, year.as_deref()).await?,
                };
                titles.films.insert(key, title);
                Ok(title)
            }
            Item::Unknown => Ok(None),
        }
    }

    /// The account's list of this name, made if there is none.
    async fn list_named(&mut self, work: &mut Work, name: &str) -> Result<i32, Refusal> {
        if let Some(list) = work.lists_named(self.user, name).await?.first() {
            self.summary.lists_updated += 1;
            return Ok(list.id);
        }
        let list = work.restore_list((self.user, name), (None, None)).await?;
        self.summary.lists += 1;
        Ok(list)
    }

    async fn put_list(&mut self, list: &List, titles: &mut Titles) -> Result<(), Refusal> {
        // Before the list is held: a catalogue may take its time, and its owner's own additions
        // must not wait for that.
        let mut found = Vec::new();
        for item in &list.items {
            found.extend(self.title_of(item, titles).await?);
        }
        let mut work = self.begin().await?;
        let id = self.list_named(&mut work, &list.name).await?;
        if !work.lock_list(id).await? {
            let user = self.user;
            tracing::warn!("list {id} of user_id={user} was deleted during the import");
            self.summary.errors += 1;
            return Ok(());
        }
        let filled = fill(&mut work, (id, &found)).await?;
        work.commit().await?;
        self.summary.list_items += filled.added;
        self.summary.list_items_skipped += list.items.len() - filled.added;
        Ok(())
    }
}

/// Imports the lists.
pub async fn import(import: &mut Import<'_>, lists: &[Option<List>]) -> Result<(), Refusal> {
    import.reporter.stage("Importing lists", lists.len());
    let entries = import.begin().await?.library_index(import.user).await?;
    let mut titles = Titles {
        of_entries: entries
            .iter()
            .map(|one| (one.entry_id, one.title_id))
            .collect(),
        series: HashMap::new(),
        films: HashMap::new(),
    };
    for (place, list) in lists.iter().enumerate() {
        import.reporter.done(place + 1);
        if let Some(list) = list {
            import.put_list(list, &mut titles).await?;
        }
    }
    Ok(())
}
