/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.815951
+ Revised: 	2026/12/25 14:35:49.815951
*/

//! The server's parts, shared by every request.

use std::collections::HashSet;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use renar_model_auth::Spent;
use renar_model_guard::{Budgets, Door};
use renar_platform_database::Database;
use renar_platform_settings::Settings;
use tokio::sync::{OnceCell, Semaphore};

use crate::counter::Counter;
use crate::site::Site;

/// How many wrong passwords may be answered late at once: past that, waiting would only pile up
/// requests.
const PENALTIES: usize = 4;

/// What the server is made of.
pub struct Options {
    /// The settings of the environment.
    pub settings: Settings,
    /// The database.
    pub database: Database,
    /// The version it says it is.
    pub version: &'static str,
}

/// The server's parts. Cloning it is cheap.
#[derive(Clone)]
pub struct App(Arc<Parts>);

/// See [`App`].
pub struct Parts {
    /// The settings of the environment.
    pub settings: Settings,
    /// The database.
    pub database: Database,
    /// The version the server says it is.
    pub version: &'static str,
    /// The passwords and codes tried so far.
    pub budgets: Budgets,
    /// The sign-in challenges that were used.
    pub spent: Spent,
    /// Room for answers made to wait.
    pub penalties: Semaphore,
    pub(crate) door: Door,
    pub(crate) bans_loaded: OnceCell<()>,
    pub(crate) site: Site,
    pub(crate) counter: Counter,
    pub(crate) strangers: Mutex<HashSet<String>>,
}

impl Deref for App {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.0
    }
}

impl App {
    /// Puts the server together.
    #[must_use]
    pub fn new(options: Options) -> Self {
        let site = Site::new(&options.settings.seeds);
        Self(Arc::new(Parts {
            settings: options.settings,
            database: options.database,
            version: options.version,
            budgets: Budgets::default(),
            spent: Spent::default(),
            penalties: Semaphore::new(PENALTIES),
            door: Door::default(),
            bans_loaded: OnceCell::new(),
            site,
            counter: Counter::default(),
            strangers: Mutex::default(),
        }))
    }
}
