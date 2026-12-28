/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.367360
+ Revised: 	2026/12/28 04:41:27.439356
*/

//! Connections, and the transactions requests work in.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use renar_platform_settings::{DatabaseLimits, Secret};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

use crate::address::{ConnectError, options, sslmode};
use crate::{Failure, Kind, Result};

/// How long a request waits for a connection, a new one or another request's.
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// How long [`Database::begin_giving_way`] waits for a row: less than the second (`deadlock_timeout`)
/// after which the database looks for transactions that block each other, and ends one of them.
const GIVES_WAY: &str = "400ms";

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

    /// Lets each statement of this transaction take as long as it needs: for what has to be done whole
    /// however much there is.
    pub(crate) async fn take_time(&mut self) -> Result<()> {
        let unlimited = sqlx::query("SET LOCAL statement_timeout = 0");
        unlimited.execute(&mut *self.0).await?;
        Ok(())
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
            .max_connections(limits.connections)
            .acquire_timeout(CONNECT_LIMIT)
            .after_connect(|connection, _| {
                // It guesses that some statements take long, and then compiles them for 50 ms to
                // save less than one.
                Box::pin(async move {
                    sqlx::query("SET jit = off").execute(connection).await?;
                    Ok(())
                })
            })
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

    /// When it is spoken to with TLS, as `PostgreSQL`'s own programs call it (`sslmode`).
    #[must_use]
    pub fn sslmode(&self) -> &'static str {
        sslmode(&self.pool.connect_options())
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

    /// Opens one for work that holds very many rows, or holds them in another order than requests do:
    /// it gives way ([`Failure::gave_way`]) before the database would end somebody's request for
    /// blocking it. Whoever began it tries again later.
    ///
    /// # Errors
    ///
    /// When no connection is to be had.
    pub async fn begin_giving_way(&self) -> Result<Work> {
        let mut work = self.begin().await?;
        let limit = sqlx::query("SELECT set_config('lock_timeout', $1, true)");
        limit.bind(GIVES_WAY).execute(&mut *work.0).await?;
        Ok(work)
    }

    /// Opens a transaction for the server's own chores, without time limits.
    pub(crate) async fn begin_chore(&self) -> Result<Transaction<'static, Postgres>> {
        Ok(self.pool.begin().await?)
    }

    /// Whether it answers at all: after a failure, whether to go on with something else.
    pub async fn answers(&self) -> bool {
        sqlx::query("SELECT").execute(&self.pool).await.is_ok()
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

#[cfg(test)]
mod tests {
    use renar_test_database::TestSchema;

    use super::*;

    const LIMITS: DatabaseLimits = DatabaseLimits {
        connections: 2,
        statement_s: 5,
        idle_transaction_s: 5,
    };

    #[tokio::test]
    async fn no_more_connections_are_opened_than_allowed() {
        let schema = TestSchema::new().await;
        let database = Database::new(&schema.address(), LIMITS).expect("an address");
        let held = [database.begin().await, database.begin().await];
        assert!(held.iter().all(Result::is_ok));
        assert!(database.pool.try_begin().await.expect("a look").is_none());
        assert_eq!(database.pool.size(), LIMITS.connections);
        drop(held);
        database.close().await;
        schema.remove().await;
    }

    #[tokio::test]
    async fn no_statement_is_compiled_before_it_runs() {
        let schema = TestSchema::new().await;
        let database = Database::new(&schema.address(), LIMITS).expect("an address");
        let jit: String = sqlx::query_scalar("SHOW jit")
            .fetch_one(&database.pool)
            .await
            .expect("a setting");
        assert_eq!(jit, "off");
        database.close().await;
        schema.remove().await;
    }
}
