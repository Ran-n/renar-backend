/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.659075
+ Revised: 	2026/12/25 20:16:44.647089
*/

//! Listening, and the chores beside it.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::connect_info::Connected;
use axum::extract::{ConnectInfo, Request, State};
use axum::response::Response;
use axum::serve::{IncomingStream, Listener};
use renar_api_shared::{
    App, Routes, Server, keep_counts, keep_site_settings, keep_tidy, write_counts,
};
use renar_upkeep::Task;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::https::Guarded;

/// How long requests may take to finish once the server is told to stop.
const LAST_REQUESTS: Duration = Duration::from_secs(5);
/// How long the database may take for the last counts, and then to say goodbye.
const LAST_QUERIES: Duration = Duration::from_secs(5);

/// Who is at the other end of a connection.
#[derive(Debug, Clone, Copy)]
pub struct Caller(SocketAddr);

impl Connected<IncomingStream<'_, TcpListener>> for Caller {
    fn connect_info(connection: IncomingStream<'_, TcpListener>) -> Self {
        Self(*connection.remote_addr())
    }
}

impl Connected<IncomingStream<'_, Guarded>> for Caller {
    fn connect_info(connection: IncomingStream<'_, Guarded>) -> Self {
        Self(*connection.remote_addr())
    }
}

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
    ConnectInfo(Caller(socket)): ConnectInfo<Caller>,
    request: Request,
) -> Response {
    server.answer(socket, request).await
}

fn start_chores(app: &App, tasks: Vec<Task>) -> JoinSet<()> {
    let mut chores = JoinSet::new();
    chores.spawn(keep_site_settings(app.clone()));
    chores.spawn(keep_counts(app.clone()));
    if app.settings.abuse_guard_enabled {
        chores.spawn(keep_tidy(app.clone()));
    }
    for task in tasks {
        chores.spawn(task.keep(app.clone()));
    }
    chores
}

/// Answers requests at a port, a plain or a guarded one, and does the periodic tasks beside it, until `stop`. Then it ends
/// the event streams, lets the requests under way finish, stops the tasks where they are and
/// writes down what is still in memory.
///
/// # Errors
///
/// When the port fails.
pub async fn serve<P: Listener<Addr = SocketAddr>>(
    app: App,
    (port, tasks): (P, Vec<Task>),
    stop: impl Future<Output = ()>,
) -> io::Result<()>
where
    Caller: for<'a> Connected<IncomingStream<'a, P>>,
{
    renar_api_transfers::sweep(&app);
    let mut chores = start_chores(&app, tasks);
    let server = Arc::new(Server::new(app.clone(), routes()));
    let router = Router::new().fallback(answer).with_state(server);
    let service = router.into_make_service_with_connect_info::<Caller>();
    let (stopping, mut stopped) = watch::channel(false);
    let told = async move { drop(stopped.wait_for(|stopping| *stopping).await) };
    let serving = tokio::spawn(
        axum::serve(port, service)
            .with_graceful_shutdown(told)
            .into_future(),
    );
    let stop = async {
        stop.await;
        app.events.close();
    };
    let ended = finish_after(serving, (stop, stopping)).await;
    chores.shutdown().await;
    write_the_last(&app).await;
    ended
}

/// What must not be lost, each within a limit, so nothing keeps the server from ending.
async fn write_the_last(app: &App) {
    if tokio::time::timeout(LAST_REQUESTS, app.settled())
        .await
        .is_err()
    {
        tracing::error!("work left for after an answer didn't end in time, such as an e-mail");
    }
    let counted = async { write_counts(app).await || write_counts(app).await };
    if !matches!(tokio::time::timeout(LAST_QUERIES, counted).await, Ok(true)) {
        tracing::error!("the last calls couldn't be counted: they are lost");
    }
    if tokio::time::timeout(LAST_QUERIES, app.database.close())
        .await
        .is_err()
    {
        tracing::warn!("the database is left with connections still open");
    }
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
