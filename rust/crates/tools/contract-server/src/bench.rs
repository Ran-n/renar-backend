/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.932113
+ Revised: 	2026/12/29 17:07:28.451736
*/

//! The server under test, which can be put back to how a new one is.

use std::error::Error;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use renar_api_shared::{App, Outside, Server};
use renar_model_auth::HashCost;
use renar_outside_access::Access;
use renar_outside_leaks::NotSetUp;
use renar_outside_turnstile::Turnstile;
use renar_platform_settings::Settings;
use renar_server::{StartError, prepare_with, routes};
use sqlx::{AssertSqlSafe, PgPool};
use tokio::sync::{Notify, RwLock};

use crate::catalogues::{NOWHERE, StandIns};
use crate::hooks;
use crate::mailbox::Mailbox;
use crate::place::Place;
use crate::profile::Profile;

/// What an empty database has all the same (`platform/database/migrations/baseline.sql`).
const FIRST_ROWS: &str = "INSERT INTO app_counters (id, total_users) VALUES (1, 0);
    INSERT INTO streaming_providers (id, name) VALUES
        (1000002, 'Disc'), (1000003, 'File'), (1000008, 'Other');";

/// A server and its parts.
struct Live {
    app: App,
    server: Server,
}

/// See the module.
pub struct Bench {
    settings: Settings,
    /// For the test-only routes' own statements.
    pub pool: PgPool,
    /// The letters that were "sent".
    pub mailbox: Mailbox,
    stand_ins: StandIns,
    /// Requests share it; a reset has it alone.
    live: RwLock<Live>,
    stop: Notify,
}

/// What the server reaches outside itself.
type Around<'a> = (&'a Mailbox, &'a StandIns);

fn outside(settings: &Settings, (mailbox, stand_ins): Around<'_>) -> Outside {
    Outside {
        mailer: Arc::new(mailbox.clone()),
        turnstile: Turnstile::at(NOWHERE),
        access: Access::at(NOWHERE, ""),
        hash_cost: HashCost::LEAST,
        leaks: Err(NotSetUp::NoProxy),
        catalogues: stand_ins.catalogues(settings),
    }
}

/// A server that has seen no request.
async fn live(settings: &Settings, around: Around<'_>) -> Result<Live, StartError> {
    let app = prepare_with(settings.clone(), outside(settings, around)).await?;
    let server = Server::new(app.clone(), routes());
    Ok(Live { app, server })
}

impl Bench {
    /// A server at a place.
    ///
    /// # Errors
    ///
    /// When it can't start.
    pub async fn new(place: &Place, profile: Profile) -> Result<Self, Box<dyn Error>> {
        let settings = profile.settings(&place.address(), place.folder())?;
        let pool = PgPool::connect(place.address().expose()).await?;
        let mailbox = Mailbox::default();
        let stand_ins = StandIns::start().await?;
        let live = RwLock::new(live(&settings, (&mailbox, &stand_ins)).await?);
        Ok(Self {
            settings,
            pool,
            mailbox,
            stand_ins,
            live,
            stop: Notify::new(),
        })
    }

    /// Answers a request. The work it leaves for after the answer is done before the answer goes
    /// out, so the next request never meets it half done.
    pub async fn answer(&self, socket: SocketAddr, request: Request) -> Response {
        if hooks::is_hook(request.uri().path()) {
            return hooks::answer(self, request).await;
        }
        let live = self.live.read().await;
        let response = live.server.answer(socket, request).await;
        live.app.settled().await;
        response
    }

    /// The server's parts, for the test-only routes.
    pub async fn app(&self) -> App {
        self.live.read().await.app.clone()
    }

    /// Empties the database and the server's memory. Numbers start at 1 again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn reset(&self) -> Result<(), Box<dyn Error + Send + Sync>> {
        let mut now = self.live.write().await;
        now.app.settled().await;
        let named = "SELECT string_agg(quote_ident(tablename), ', ') FROM pg_tables
            WHERE schemaname = current_schema() AND tablename <> 'alembic_version'";
        let tables: String = sqlx::query_scalar(named).fetch_one(&self.pool).await?;
        let empty = format!("TRUNCATE {tables} RESTART IDENTITY CASCADE; {FIRST_ROWS}");
        sqlx::raw_sql(AssertSqlSafe(empty))
            .execute(&self.pool)
            .await?;
        self.mailbox.empty();
        now.app.database.close().await;
        *now = live(&self.settings, (&self.mailbox, &self.stand_ins)).await?;
        Ok(())
    }

    /// Asks the server to end.
    pub fn stop(&self) {
        self.stop.notify_one();
    }

    /// Ends once it is asked to.
    pub async fn told_to_stop(&self) {
        self.stop.notified().await;
    }

    /// Closes every connection, so the schema can go.
    pub async fn close(&self) {
        self.live.read().await.app.database.close().await;
        self.pool.close().await;
    }
}
