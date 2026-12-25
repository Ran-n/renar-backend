/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.358377
+ Revised: 	2026/12/25 15:41:00.760262
*/

//! The site's settings, kept in memory: a request never waits for them.

use std::sync::{Arc, PoisonError, RwLock};

use renar_platform_database::SiteSettings;
use renar_platform_settings::Seeds;

use crate::App;

/// The settings last read, or those the environment gives until the first time.
pub(crate) struct Site(RwLock<Arc<SiteSettings>>);

impl Site {
    /// # Panics
    ///
    /// When a number of the environment is too large for its column: no database could hold it.
    pub(crate) fn new(seeds: &Seeds) -> Self {
        let settings = SiteSettings::seeded(seeds).expect("the settings fit their columns");
        Self(RwLock::new(Arc::new(settings)))
    }

    pub(crate) fn set(&self, settings: SiteSettings) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
    }
}

impl App {
    /// The site's settings, a few seconds old at most.
    #[must_use]
    pub fn site(&self) -> Arc<SiteSettings> {
        Arc::clone(&self.site.0.read().unwrap_or_else(PoisonError::into_inner))
    }
}
