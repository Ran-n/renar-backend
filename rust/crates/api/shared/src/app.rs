/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.815951
+ Revised: 	2026/12/25 21:08:14.245553
*/

//! The server's parts, shared by every request.

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use renar_model_auth::{Hasher, Spent};
use renar_model_guard::{Budgets, Door};
use renar_outside_access::Access;
use renar_outside_mail::Mailer;
use renar_outside_turnstile::Turnstile;
use renar_platform_database::Database;
use renar_platform_pictures::Pictures;
use renar_platform_settings::Settings;
use tokio::sync::{OnceCell, Semaphore};
use tokio_util::task::TaskTracker;

use crate::counter::Counter;
use crate::events::Events;
use crate::outside::{Catalogues, Outside};
use crate::site::Site;

/// How many wrong passwords may be answered late at once: past that, waiting would only pile up
/// requests.
const PENALTIES: usize = 4;

/// How many pictures are decoded at once. One of 50 million pixels, as phones take them, needs
/// some 300 to 400 MB while it is turned and scaled, which a small server has once at most.
const DECODED_AT_ONCE: usize = 1;

/// What the server is made of.
pub struct Options {
    /// The settings of the environment.
    pub settings: Settings,
    /// The database.
    pub database: Database,
    /// The version it says it is.
    pub version: &'static str,
    /// What it reaches outside itself.
    pub outside: Outside,
}

/// What is called when someone's watches changed: with the server's parts and their number.
pub type WatchListener = fn(App, i32) -> Pin<Box<dyn Future<Output = ()> + Send>>;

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
    /// Room to decode a picture ([`App::decode`]).
    pub(crate) decoding: Arc<Semaphore>,
    /// Makes password hashes.
    pub hasher: Hasher,
    /// Sends e-mail.
    pub mailer: Arc<dyn Mailer>,
    /// Checks that whoever signs up is a person.
    pub turnstile: Turnstile,
    /// Who knows what films, series and books there are.
    pub catalogues: Catalogues,
    /// The folder of pictures.
    pub pictures: Pictures,
    /// Tells open sessions of changes.
    pub events: Events,
    memories: Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    listeners: Mutex<Vec<WatchListener>>,
    after: TaskTracker,
    pub(crate) gate: Access,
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
        let after = TaskTracker::new();
        // Closed only means that its end may be waited for: work is still taken.
        after.close();
        Self(Arc::new(Parts {
            database: options.database,
            version: options.version,
            budgets: Budgets::default(),
            spent: Spent::default(),
            penalties: Semaphore::new(PENALTIES),
            decoding: Arc::new(Semaphore::new(DECODED_AT_ONCE)),
            hasher: Hasher::new(options.outside.hash_cost),
            mailer: options.outside.mailer,
            turnstile: options.outside.turnstile,
            catalogues: options.outside.catalogues,
            pictures: Pictures::new(&options.settings.media_dir),
            events: Events::default(),
            memories: Mutex::default(),
            listeners: Mutex::default(),
            after,
            gate: options.outside.access,
            door: Door::default(),
            bans_loaded: OnceCell::new(),
            site,
            counter: Counter::default(),
            strangers: Mutex::default(),
            settings: options.settings,
        }))
    }

    /// What an area of routes keeps in memory: one `T` for the whole server, empty at first. Each
    /// area has types of its own, so none needs a place here.
    #[must_use]
    pub fn memory<T: Any + Default + Send + Sync>(&self) -> Arc<T> {
        let mut memories = self.memories.lock().unwrap_or_else(PoisonError::into_inner);
        let memory = memories
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Arc::new(T::default()));
        Arc::clone(memory).downcast().unwrap_or_default()
    }

    /// Has a function called each time someone's watches changed ([`App::watched`]).
    pub fn on_watch(&self, listener: WatchListener) {
        let mut listeners = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.push(listener);
    }

    /// Tells those who asked for it that someone's watches changed. Call it once the change is
    /// committed, before the answer: what they do with it, such as giving a badge, is there by the
    /// time the app looks. What fails there never undoes the watch.
    pub async fn watched(&self, user_id: i32) {
        // The lock is let go before any of them runs.
        let listeners = {
            let held = self.listeners.lock();
            held.unwrap_or_else(PoisonError::into_inner).clone()
        };
        for listener in listeners {
            listener(self.clone(), user_id).await;
        }
    }

    /// Leaves work for after the answer, such as sending an e-mail.
    pub fn later(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.after.spawn(work);
    }

    /// Does work that must be done whole, and gives what comes of it. Whoever waits here may be
    /// dropped, as a request is when its caller hangs up: the work goes on all the same.
    pub async fn to_the_end<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> T {
        match self.after.spawn(work).await {
            Ok(done) => done,
            Err(ended) => match ended.try_into_panic() {
                Ok(panic) => std::panic::resume_unwind(panic),
                // Nobody stops such work but the end of the program.
                Err(_) => std::future::pending().await,
            },
        }
    }

    /// Waits until no work left for after an answer is under way.
    pub async fn settled(&self) {
        self.after.wait().await;
    }
}
