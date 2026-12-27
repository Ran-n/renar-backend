/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.722503
+ Revised: 	2026/12/27 23:59:19.851194
*/

//! What must be right before the server answers anyone.

use renar_api_shared::{App, Options, Outside, load_site_settings};
use renar_platform_database::{ConnectError, Database, Failure, History, Prepared, SchemaError};
use renar_platform_settings::Settings;

use crate::version;

/// Why the server doesn't start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// Anyone could make a sign-in.
    #[error("{0}: make one with `openssl rand -base64 48`")]
    ForgeableKey(String),
    /// The environment still names the panel's old shared login.
    #[error("{0}")]
    LeftoverLogin(String),
    /// No database can be at that address.
    #[error(transparent)]
    Address(#[from] ConnectError),
    /// The database isn't one this server knows.
    #[error(transparent)]
    Schema(#[from] SchemaError),
    /// The database failed.
    #[error("the database failed: {0}")]
    Database(#[from] Failure),
}

/// Checks the settings and the database, and puts the server's parts together, with the real
/// services outside it.
///
/// # Errors
///
/// [`StartError`], whose text is for whoever starts the server.
pub async fn prepare(settings: Settings) -> Result<App, StartError> {
    let outside = Outside::real(&settings, version());
    prepare_with(settings, outside).await
}

/// The same with other services outside it. An empty database gets its tables; one with today's
/// schema is left as it is.
///
/// # Errors
///
/// [`StartError`], whose text is for whoever starts the server.
pub async fn prepare_with(settings: Settings, outside: Outside) -> Result<App, StartError> {
    if let Some(problem) = settings.forgeable_key() {
        return Err(StartError::ForgeableKey(problem));
    }
    let database = Database::new(&settings.database_url, settings.database_limits)?;
    match database.prepare(History::OURS).await? {
        Prepared::Created => tracing::warn!("the database was empty: its tables were made"),
        Prepared::Recognised => tracing::info!("the database has the schema this server knows"),
    }
    refuse_leftover_login(&settings, &database).await?;
    let app = App::new(Options {
        settings,
        database,
        version: version(),
        outside,
    });
    for listener in renar_api_statistics::WATCHERS {
        app.on_watch(*listener);
    }
    load_site_settings(&app).await?;
    Ok(app)
}

/// The parts a command needs, beside a server that may be running: the database is taken as it
/// is, and nobody is answered.
///
/// # Errors
///
/// When the address of the database isn't one.
pub fn for_a_command(settings: Settings) -> Result<App, StartError> {
    let outside = Outside::real(&settings, version());
    let database = Database::new(&settings.database_url, settings.database_limits)?;
    Ok(App::new(Options {
        settings,
        database,
        version: version(),
        outside,
    }))
}

/// The panel once had one shared login. Its lines in the environment mean someone still counts on
/// it; without an admin account yet, deleting them first would lock the owner out.
async fn refuse_leftover_login(settings: &Settings, db: &Database) -> Result<(), StartError> {
    if settings.admin.leftover_login.is_empty() {
        return Ok(());
    }
    let named = settings.admin.leftover_login.join(", ");
    let problem = if db.begin().await?.has_admin().await? {
        format!(
            "{named} in the server's environment (/etc/renar/renar.env): the shared admin login is \
             gone and is no longer read; delete these lines"
        )
    } else {
        format!(
            "{named} in the server's environment (/etc/renar/renar.env): the shared admin login is \
             gone. First give your own account the admin role (sudo renar admin-grant <username> \
             admin), then delete these lines and start the server again"
        )
    };
    Err(StartError::LeftoverLogin(problem))
}
