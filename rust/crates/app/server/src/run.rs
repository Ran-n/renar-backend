/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.659075
+ Revised: 	2026/12/25 19:45:11.337553
*/

//! Listening, and the chores beside it.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::response::Response;
use renar_api_shared::{
    App, Routes, Server, keep_counts, keep_site_settings, keep_tidy, write_counts,
};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinSet;

/// How long requests may take to finish once the server is told to stop.
const LAST_REQUESTS: Duration = Duration::from_secs(5);

/// Opens the port.
///
/// # Errors
///
/// When it is taken or not allowed.
pub async fn listen(address: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(address).await
}

/// Every route, in the order they are tried.
#[must_use]
pub fn routes() -> Routes {
    let areas = [
        renar_api_account::routes(),
        // Before the library, whose `/media/{item_id}` would take `/media/reviews`.
        renar_api_social::routes(),
        renar_api_catalogue::routes(),
        renar_api_library::routes(),
        renar_api_statistics::routes(),
        renar_api_catalogue::streaming(),
        renar_api_service::images(),
        renar_api_transfers::routes(),
        renar_api_panel::routes(),
        renar_api_service::routes(),
    ];
    Routes::new(areas.into_iter().flatten().collect())
}

async fn answer(
    State(server): State<Arc<Server>>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    server.answer(socket, request).await
}

fn start_chores(app: &App) -> JoinSet<()> {
    let mut chores = JoinSet::new();
    chores.spawn(keep_site_settings(app.clone()));
    chores.spawn(keep_counts(app.clone()));
    if app.settings.abuse_guard_enabled {
        chores.spawn(keep_tidy(app.clone()));
    }
    chores
}

/// Answers requests until `stop`, then lets the ones under way finish and writes down what is
/// still in memory.
///
/// # Errors
///
/// When the port fails.
pub async fn serve(app: App, port: TcpListener, stop: impl Future<Output = ()>) -> io::Result<()> {
    renar_api_transfers::sweep(&app);
    let mut chores = start_chores(&app);
    let server = Arc::new(Server::new(app.clone(), routes()));
    let router = Router::new().fallback(answer).with_state(server);
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let (stopping, mut stopped) = watch::channel(false);
    let told = async move { drop(stopped.wait_for(|stopping| *stopping).await) };
    let serving = tokio::spawn(
        axum::serve(port, service)
            .with_graceful_shutdown(told)
            .into_future(),
    );
    let ended = finish_after(serving, (stop, stopping)).await;
    chores.shutdown().await;
    if tokio::time::timeout(LAST_REQUESTS, app.settled())
        .await
        .is_err()
    {
        tracing::error!("work left for after an answer didn't end in time, such as an e-mail");
    }
    if !write_counts(&app).await && !write_counts(&app).await {
        tracing::error!("the last calls couldn't be counted: they are lost");
    }
    app.database.close().await;
    ended
}

/// Waits for `stop`, tells the server, and gives it a last moment. A server that ends on its own
/// failed.
async fn finish_after(
    mut serving: tokio::task::JoinHandle<io::Result<()>>,
    (stop, stopping): (impl Future<Output = ()>, watch::Sender<bool>),
) -> io::Result<()> {
    tokio::select! {
        ended = &mut serving => return ended.map_err(io::Error::other)?,
        () = stop => stopping.send_replace(true),
    };
    if let Ok(ended) = tokio::time::timeout(LAST_REQUESTS, &mut serving).await {
        return ended.map_err(io::Error::other)?;
    }
    tracing::warn!("some requests didn't finish in time and are cut off");
    serving.abort();
    Ok(())
}
