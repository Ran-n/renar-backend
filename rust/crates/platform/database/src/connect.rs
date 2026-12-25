/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.367360
+ Revised: 	2026/12/25 14:42:39.496021
*/

//! Connections, and the transactions requests work in.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use renar_platform_settings::{DatabaseLimits, Secret};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool, Postgres, Transaction};

use crate::{Failure, Kind, Result};

const MAX_CONNECTIONS: u32 = 15;
/// How long a request waits for a connection, a new one or another request's.
const CONNECT_LIMIT: Duration = Duration::from_secs(5);

/// The address isn't one of a Postgres database. It holds a password, so it isn't shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("DATABASE_URL isn't the address of a Postgres database")]
pub struct ConnectError;

/// A transaction. Dropping it without [`Work::commit`] undoes it.
pub struct Work(pub(crate) Transaction<'static, Postgres>);

impl Work {
    /// Keeps what was done.
    ///
    /// # Errors
    ///
    /// When the database refuses.
    pub async fn commit(self) -> Result<()> {
        Ok(self.0.commit().await?)
    }
}

/// The database.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: PgPool,
    limits: DatabaseLimits,
    /// Connections opened before this moment are closed instead of used again.
    stale_before: Arc<Mutex<Option<Instant>>>,
}

fn options(address: &Secret) -> std::result::Result<PgConnectOptions, ConnectError> {
    // SQLAlchemy names its driver in the scheme: postgresql+psycopg://
    let (scheme, rest) = address.expose().split_once("://").ok_or(ConnectError)?;
    if !matches!(scheme.split('+').next(), Some("postgresql" | "postgres")) {
        return Err(ConnectError);
    }
    let options: PgConnectOptions = format!("{scheme}://{rest}")
        .parse()
        .map_err(|_| ConnectError)?;
    Ok(options.disable_statement_logging())
}

fn is_stale(stale_before: &Mutex<Option<Instant>>, age: Duration) -> bool {
    let moment = *stale_before.lock().unwrap_or_else(PoisonError::into_inner);
    let opened = Instant::now().checked_sub(age);
    moment.is_some_and(|moment| opened.is_none_or(|opened| opened < moment))
}

impl Database {
    /// The database at an address like `postgresql://host/name`. Nothing connects
    /// until the first statement.
    ///
    /// # Errors
    ///
    /// When it isn't such an address.
    pub fn new(
        address: &Secret,
        limits: DatabaseLimits,
    ) -> std::result::Result<Self, ConnectError> {
        let stale_before = Arc::<Mutex<Option<Instant>>>::default();
        let shared = Arc::clone(&stale_before);
        let pool = PgPoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .acquire_timeout(CONNECT_LIMIT)
            .before_acquire(move |_, connection| {
                let usable = !is_stale(&shared, connection.age);
                Box::pin(async move { Ok(usable) })
            })
            .connect_lazy_with(options(address)?);
        Ok(Self {
            pool,
            limits,
            stale_before,
        })
    }

    /// Opens a transaction for a request, whose statements and pauses have time limits, so a bug
    /// can't hold a connection and its locks for ever.
    ///
    /// # Errors
    ///
    /// When no connection is to be had.
    pub async fn begin(&self) -> Result<Work> {
        let mut transaction = self.pool.begin().await?;
        let limits = "SELECT set_config('statement_timeout', $1, true),
            set_config('idle_in_transaction_session_timeout', $2, true)";
        sqlx::query(limits)
            .bind(format!("{}s", self.limits.statement_s))
            .bind(format!("{}s", self.limits.idle_transaction_s))
            .execute(&mut *transaction)
            .await?;
        Ok(Work(transaction))
    }

    /// Opens a transaction for the server's own chores, without time limits.
    pub(crate) async fn begin_chore(&self) -> Result<Transaction<'static, Postgres>> {
        Ok(self.pool.begin().await?)
    }

    /// After a failure of [`Kind::StalePlan`]: no connection opened so far is used again.
    pub fn heal(&self, failure: &Failure) {
        if failure.kind() == Kind::StalePlan {
            *self
                .stale_before
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        }
    }

    /// Closes every connection.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}
