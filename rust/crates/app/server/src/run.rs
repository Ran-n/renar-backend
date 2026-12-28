/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.659075
+ Revised: 	2026/12/28 09:32:42.861759
*/

//! Listening, and the chores beside it.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::serve::Listener;
use hyper_util::server::graceful::GracefulShutdown;
use renar_api_shared::{
    App, Routes, Server, keep_chosen_tasks, keep_counts, keep_shared_out, keep_site_settings,
    keep_tidy, write_counts,
};
use renar_upkeep::{Task, unending};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use crate::port::Port;
use crate::talk::talk;

/// How long requests may take to finish once the server is told to stop.
const LAST_REQUESTS: Duration = Duration::from_secs(5);
/// How long the database may take for the last counts, and then to say goodbye.
const LAST_QUERIES: Duration = Duration::from_secs(5);

/// Opens the port, for `most` connections at once.
///
/// # Errors
///
/// When it is taken or not allowed.
pub async fn listen(address: SocketAddr, most: u32) -> io::Result<Port> {
    Port::open(address, most).await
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

/// Speaks with everyone who comes through the port until `stopped`, then lets each finish what
/// was asked. Dropping it cuts them off.
async fn receive<P: Listener<Addr = SocketAddr>>(
    mut port: P,
    server: Arc<Server>,
    mut stopped: watch::Receiver<bool>,
) {
    let graceful = GracefulShutdown::new();
    let mut talks = JoinSet::new();
    loop {
        tokio::select! {
            (caller, from) = port.accept() => {
                let server = Arc::clone(&server);
                let answer = move |request| {
                    let server = Arc::clone(&server);
                    async move { server.answer(from, request).await }
                };
                let talk = graceful.watch(talk(caller, answer));
                talks.spawn(async move {
                    if let Err(error) = talk.await {
                        tracing::debug!("the connection of {from} broke off: {error}");
                    }
                });
            }
            Some(_) = talks.join_next() => {}
            _ = stopped.wait_for(|stopping| *stopping) => break,
        }
    }
    drop(port);
    graceful.shutdown().await;
}

type Chore = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Everything the server does beside answering, each for ever, whatever goes wrong in it.
fn start_chores(app: &App, tasks: Vec<Task>) -> JoinSet<()> {
    let mut chores = JoinSet::new();
    let mut keep = |what: &'static str, begin: fn(App) -> Chore| {
        let app = app.clone();
        chores.spawn(async move { unending(what, || begin(app.clone())).await });
    };
    keep("reading the site's settings", |app| {
        Box::pin(keep_site_settings(app))
    });
    keep("reading which tasks are on", |app| {
        Box::pin(keep_chosen_tasks(app))
    });
    keep("counting calls", |app| Box::pin(keep_counts(app)));
    keep("sharing out what titles changed", |app| {
        Box::pin(keep_shared_out(app))
    });
    keep("looking for overdue badges", |app| {
        Box::pin(renar_api_statistics::badges::keep_overdue(app))
    });
    keep("fetching the lists of books", |app| {
        Box::pin(renar_api_catalogue::keep_book_lists(app))
    });
    keep("marking late seasons", |app| {
        Box::pin(renar_api_library::keep_late_seasons(app))
    });
    if app.settings.abuse_guard_enabled {
        keep("tidying up after the guard", |app| Box::pin(keep_tidy(app)));
    }
    for task in tasks {
        let app = app.clone();
        chores.spawn(async move { unending(task.key(), || task.keep(app.clone())).await });
    }
    chores
}

/// Answers requests at a port, a plain or a guarded one, and does the periodic tasks beside it, until `stop`. Then it ends
/// the event streams, lets the requests under way finish, stops the tasks where they are and
/// writes down what is still in memory.
///
/// # Errors
///
/// When what answers them breaks down.
pub async fn serve<P: Listener<Addr = SocketAddr>>(
    app: App,
    (port, tasks): (P, Vec<Task>),
    stop: impl Future<Output = ()>,
) -> io::Result<()> {
    renar_api_transfers::sweep(&app);
    renar_api_statistics::releases::sweep(&app);
    let mut chores = start_chores(&app, tasks);
    let server = Arc::new(Server::new(app.clone(), routes()));
    let (stopping, stopped) = watch::channel(false);
    let serving = tokio::spawn(receive(port, server, stopped));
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
    mut serving: JoinHandle<()>,
    (stop, stopping): (impl Future<Output = ()>, watch::Sender<bool>),
) -> io::Result<()> {
    tokio::select! {
        ended = &mut serving => return ended.map_err(io::Error::other),
        () = stop => stopping.send_replace(true),
    };
    if let Ok(ended) = tokio::time::timeout(LAST_REQUESTS, &mut serving).await {
        return ended.map_err(io::Error::other);
    }
    tracing::warn!("some requests didn't finish in time and are cut off");
    serving.abort();
    Ok(())
}
