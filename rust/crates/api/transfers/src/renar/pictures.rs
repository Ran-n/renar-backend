/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.821264
+ Revised: 	2026/12/28 08:29:10.754409
*/

//! The pictures: the account's two, and those in place of a title's or of an episode's. An
//! uploaded one is in the archive; one chosen at the catalogue is named by its address, and
//! fetched again only when it is one the app could have offered.
//!
//! Each goes through the same reading and the same rules about premium as an upload, and a place
//! that has one keeps it.

mod holder;
mod slots;
mod unpacked;

use std::collections::{BTreeMap, HashMap, HashSet, hash_map};
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use futures_util::future::join_all;
use renar_api_shared::aside;
use renar_api_titles::insist_on_artwork;
use renar_model_titles::artwork_of_source;
use renar_outside_http::NoPicture;
use renar_platform_pictures::{Fit, normal_jpeg};

use super::Import;
use crate::importing::Upload;
use crate::jobs::Imports;
use crate::refusal::Refusal;
use crate::silence::Silence;
use crate::tally::Tally;
use holder::Holder;
pub use slots::Slots;
use slots::{Place, Slot};
use unpacked::{is_archived, read_picture, unpack};

const DOWNLOADS_AT_ONCE: usize = 4;
const NOT_GIVEN: &str = "pictures the catalog didn't give";
const UNUSABLE: &str = "pictures that can't be read or are too large";
const NOT_THERE: &str = "pictures that can't be read from the archive";

/// The import of the pictures while it runs.
struct Pictures<'a, 'b> {
    import: &'a mut Import<'b>,
    dropped: Tally,
    done: usize,
    /// Of the place where the catalogue has its pictures, which isn't where it answers questions.
    silence: Silence,
}

/// The slots each picture goes into.
#[derive(Default)]
struct Sorted {
    /// By the name of a file of the archive.
    archived: BTreeMap<String, Vec<Slot>>,
    /// By its id at the catalogue and the size it is fetched in.
    chosen: BTreeMap<(String, &'static str), Vec<Slot>>,
}

impl Pictures<'_, '_> {
    fn tick(&mut self, count: usize) {
        self.done += count;
        self.import.reporter.done(self.done);
    }

    fn skip(&mut self, reason: &str, count: usize) {
        self.dropped.drop_some(reason, count);
        self.import.summary.pictures_skipped += count;
        self.tick(count);
    }

    /// The slots this account may fill today.
    async fn allowed(&mut self, mut slots: Vec<Slot>) -> Result<Vec<Slot>, Refusal> {
        let account = self.import.begin().await?.account(self.import.user).await?;
        let is_premium = account.ok_or(Refusal::AccountGone)?.is_premium(Utc::now());
        let has_banner = is_premium && self.import.app.site().perks.background;
        let before = slots.len();
        slots.retain(|slot| match slot.place {
            Place::Avatar => true,
            Place::Background => has_banner,
            _ => is_premium,
        });
        self.skip("pictures that need premium", before - slots.len());
        Ok(slots)
    }

    /// The slots without a picture yet. The others keep theirs, which is no loss to count.
    async fn free(&mut self, mut slots: Vec<Slot>) -> Result<Vec<Slot>, Refusal> {
        let entries: HashSet<i32> = slots.iter().filter_map(|slot| slot.place.entry()).collect();
        let entries: Vec<i32> = entries.into_iter().collect();
        let mut work = self.import.begin().await?;
        let mut taken: HashSet<Place> = HashSet::new();
        if let Some(own) = work.hold_own_pictures(self.import.user).await? {
            taken.extend(own.avatar.then_some(Place::Avatar));
            taken.extend(own.background.then_some(Place::Background));
        }
        for entry in work.entry_pictures(&entries).await? {
            let id = entry.entry_id;
            taken.extend(entry.poster.then_some(Place::Poster(id)));
            taken.extend(entry.backdrop.then_some(Place::Backdrop(id)));
        }
        for (entry, season, episode) in work.pictured_episodes(&entries).await? {
            taken.insert(Place::Still(entry, (season, episode)));
        }
        let before = slots.len();
        slots.retain(|slot| !taken.contains(&slot.place));
        self.tick(before - slots.len());
        Ok(slots)
    }

    fn sorted(&mut self, slots: Vec<Slot>) -> Sorted {
        let mut sorted = Sorted::default();
        for slot in slots {
            if is_archived(&slot.name) {
                let same = sorted.archived.entry(slot.name.clone());
                same.or_default().push(slot);
            } else if let Some(id) = artwork_of_source(&slot.name) {
                let same = sorted.chosen.entry((id, slot.place.size()));
                same.or_default().push(slot);
            } else {
                let reason =
                    "pictures named by neither a file of the archive nor a catalog address";
                self.skip(reason, 1);
            }
        }
        sorted
    }

    /// Unpacks the pictures of the archive and hangs them up. No more than two imports do it at
    /// once, for the room they take on the disk.
    async fn hang_archived(
        &mut self,
        (wanted, upload): (BTreeMap<String, Vec<Slot>>, &Upload),
    ) -> Result<(), Refusal> {
        if wanted.is_empty() {
            return Ok(());
        }
        let imports = self.import.app.memory::<Imports>();
        let turn = imports.pictures.acquire().await;
        let _turn = turn.map_err(|_| Refusal::Stopping)?;
        let files = wanted.keys().enumerate().map(|(place, name)| {
            let file = upload.scratch.file(&format!("picture-{place}"));
            (name.clone(), file)
        });
        let files: HashMap<String, PathBuf> = files.collect();
        let found = unpack(&imports, (upload, files.clone())).await?;
        for (name, slots) in wanted {
            let file = files.get(&name).filter(|_| found.contains(&name));
            let Some(file) = file.cloned() else {
                self.skip(NOT_THERE, slots.len());
                continue;
            };
            let read = aside(move || read_picture(&file));
            let read = read.await?.map_err(crate::refusal::disk("a picture"))?;
            match read {
                Some(bytes) => self.hang((bytes, None), slots).await?,
                None => self.skip(UNUSABLE, slots.len()),
            }
        }
        Ok(())
    }

    /// Fetches those of the catalogue, a few at a time, and hangs them up.
    async fn hang_chosen(
        &mut self,
        wanted: BTreeMap<(String, &'static str), Vec<Slot>>,
    ) -> Result<(), Refusal> {
        let mut wanted = wanted.into_iter();
        loop {
            let some: Vec<_> = wanted.by_ref().take(DOWNLOADS_AT_ONCE).collect();
            if some.is_empty() {
                return Ok(());
            }
            if self.silence.is_lasting() {
                let count = some.iter().map(|(_, slots)| slots.len()).sum();
                self.skip(NOT_GIVEN, count);
                continue;
            }
            let app = self.import.app;
            let fetches = some
                .iter()
                .map(|((id, size), _)| insist_on_artwork(app, (id, size)));
            let answers = join_all(fetches).await;
            for ((_, slots), told) in some.into_iter().zip(answers) {
                let told = told.map(|(bytes, source)| (bytes.to_vec(), Some(source)));
                self.hang_fetched(told, slots).await?;
            }
        }
    }

    /// Hangs up what the catalogue gave, and notes whether it gave an answer.
    async fn hang_fetched(
        &mut self,
        told: Result<(Vec<u8>, Option<String>), NoPicture>,
        slots: Vec<Slot>,
    ) -> Result<(), Refusal> {
        if matches!(told, Err(NoPicture::Refused | NoPicture::NotReached)) {
            self.silence.unanswered();
        } else {
            self.silence.answered();
        }
        if let Ok(picture) = told {
            return self.hang(picture, slots).await;
        }
        self.skip(NOT_GIVEN, slots.len());
        Ok(())
    }

    /// Hangs one picture up wherever it goes, read once for each size it is kept in.
    async fn hang(
        &mut self,
        (bytes, source): (Vec<u8>, Option<String>),
        slots: Vec<Slot>,
    ) -> Result<(), Refusal> {
        let bytes: Arc<[u8]> = bytes.into();
        let mut read: HashMap<Fit, Option<Vec<u8>>> = HashMap::new();
        for slot in slots {
            let fit = slot.place.fit();
            if let hash_map::Entry::Vacant(place) = read.entry(fit) {
                let raw = Arc::clone(&bytes);
                let jpeg = move || normal_jpeg(&raw, fit, None).ok();
                place.insert(self.import.app.decode(jpeg).await?);
            }
            match read.get(&fit).cloned().flatten() {
                Some(jpeg) => self.hang_one(&slot, (jpeg, source.as_deref())).await?,
                None => self.skip(UNUSABLE, 1),
            }
        }
        Ok(())
    }

    /// Hangs it in one place, unless its owner put another there meanwhile.
    async fn hang_one(
        &mut self,
        slot: &Slot,
        picture: (Vec<u8>, Option<&str>),
    ) -> Result<(), Refusal> {
        let mut work = self.import.begin().await?;
        let user = self.import.user;
        let Some(holder) = Holder::held(&mut work, (user, slot.place)).await? else {
            self.skip("pictures of a title removed during the import", 1);
            return Ok(());
        };
        if holder.is_free {
            let picture = self.import.app.keep_picture(&mut work, picture).await?;
            holder.hang(&mut work, (user, picture)).await?;
            work.commit().await?;
            self.import.summary.pictures += 1;
            if slot.place.entry().is_none() {
                self.import.app.events.publish(user, "settings_changed");
            }
        }
        self.tick(1);
        Ok(())
    }
}

/// Restores the pictures.
pub async fn restore(
    import: &mut Import<'_>,
    (slots, upload): (Slots, &Upload),
) -> Result<(), Refusal> {
    import.reporter.stage("Restoring pictures", slots.count());
    let mut pictures = Pictures {
        import,
        dropped: Tally::default(),
        done: 0,
        silence: Silence::default(),
    };
    let (slots, too_many) = slots.kept();
    pictures.skip("pictures past the most one import restores", too_many);
    let slots = pictures.allowed(slots).await?;
    let slots = pictures.free(slots).await?;
    let sorted = pictures.sorted(slots);
    pictures.hang_archived((sorted.archived, upload)).await?;
    pictures.hang_chosen(sorted.chosen).await?;
    pictures.dropped.log(pictures.import.user, "pictures");
    Ok(())
}
