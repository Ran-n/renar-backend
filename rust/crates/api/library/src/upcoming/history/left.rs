/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 23:32:35.144473
+ Revised: 	2026/12/27 23:32:35.144473
*/

//! The series whose episodes a history didn't wait for. They are fetched after the answer, each once
//! at a time however many people open theirs meanwhile.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use renar_api_shared::App;
use renar_api_titles::sync_series;
use renar_platform_database::Title;

/// The most series on their way at once. Those past it are left for the next history that is opened.
const MOST: usize = 200;

/// The series that are being fetched, by their title's number.
#[derive(Default)]
struct OnTheirWay(Mutex<HashSet<i32>>);

impl OnTheirWay {
    fn titles(&self) -> MutexGuard<'_, HashSet<i32>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a series on, unless somebody has it or there are too many.
    fn take(self: &Arc<Self>, title: i32) -> Option<Taken> {
        let mut titles = self.titles();
        let is_free = titles.len() < MOST && titles.insert(title);
        drop(titles);
        let of = Arc::clone(self);
        is_free.then_some(Taken { title, of })
    }
}

/// A series that is fetched. It is free again when this goes, whatever came of it.
struct Taken {
    title: i32,
    of: Arc<OnTheirWay>,
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.of.titles().remove(&self.title);
    }
}

async fn fetch(app: App, left: Vec<(Title, Taken)>) {
    for (title, taken) in left {
        if let Err(error) = sync_series(&app, &title, None).await {
            tracing::error!("the episodes of title {} wait: {error:?}", title.id);
        }
        drop(taken);
    }
}

/// Fetches the episodes of these series once the request is answered.
pub fn fetch_later(app: &App, titles: Vec<Title>) {
    let every = app.memory::<OnTheirWay>();
    let left = titles.into_iter().filter_map(|title| {
        let taken = every.take(title.id)?;
        Some((title, taken))
    });
    let left: Vec<_> = left.collect();
    if !left.is_empty() {
        app.later(fetch(app.clone(), left));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{MOST, OnTheirWay};

    #[test]
    fn a_series_is_fetched_once_at_a_time() {
        let every = Arc::new(OnTheirWay::default());
        let taken = every.take(1);
        assert!(taken.is_some() && every.take(1).is_none());
        drop(taken);
        assert!(every.take(1).is_some());
    }

    #[test]
    fn only_so_many_are_on_their_way() {
        let every = Arc::new(OnTheirWay::default());
        let taken: Vec<_> = (0..).map_while(|id| every.take(id)).collect();
        assert_eq!(taken.len(), MOST);
    }
}
