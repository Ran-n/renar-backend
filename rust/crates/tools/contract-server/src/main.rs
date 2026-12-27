/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.344833
+ Revised: 	2026/12/27 18:12:54.359809
*/

//! The Rust server as the contract's checker needs it (`tests/contract/check.py`): on an emptied
//! scratch database, with nothing real behind it, and with the test-only routes under
//! `/_contract/` and `/_itest/`.
//!
//! It is a program of its own on purpose. The server people run is `renar-server`, which doesn't
//! know this crate, so no setting, file or request can turn these routes on there.
//!
//! ```text
//! cargo run -p renar-contract-server -- --port 8011 [--profile guarded]
//! ```

mod bench;
mod catalogues;
mod hooks;
mod mailbox;
mod place;
mod profile;

use std::error::Error;
use std::net::{Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::response::Response;
use tokio::net::TcpListener;
use tracing::level_filters::LevelFilter;

use bench::Bench;
use place::Place;
use profile::Profile;

/// What was asked for on the command line.
struct Wanted {
    port: u16,
    profile: Profile,
}

fn wanted(mut given: impl Iterator<Item = String>) -> Result<Wanted, String> {
    let (mut port, mut profile) = (None, Profile::Main);
    while let Some(name) = given.next() {
        let value = given.next().unwrap_or_default();
        let wrong = || format!("{name} can't be {value:?}");
        match name.as_str() {
            "--port" => port = Some(value.parse().map_err(|_| wrong())?),
            "--profile" => profile = Profile::named(&value).ok_or_else(wrong)?,
            _ => return Err(format!("{name} isn't an option: --port, --profile")),
        }
    }
    let port = port.ok_or("--port is needed")?;
    Ok(Wanted { port, profile })
}

async fn answer(
    State(bench): State<Arc<Bench>>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    bench.answer(socket, request).await
}

/// Answers until it is told to stop: with Ctrl+C, or by `POST /_contract/stop`.
async fn serve(bench: &Arc<Bench>, port: u16) -> Result<(), Box<dyn Error>> {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let address = port.local_addr()?;
    let router = Router::new().fallback(answer).with_state(Arc::clone(bench));
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    tracing::info!("answering on http://{address}");
    let stop = {
        let bench = Arc::clone(bench);
        async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                () = bench.told_to_stop() => {}
            }
        }
    };
    Ok(axum::serve(port, service)
        .with_graceful_shutdown(stop)
        .await?)
}

async fn run() -> Result<(), Box<dyn Error>> {
    let wanted = wanted(std::env::args().skip(1))?;
    let place = Place::take().await?;
    let name = place.schema().to_owned();
    let _writing = renar_platform_logging::start(LevelFilter::INFO, place.folder())?;
    tracing::info!(
        "on the throwaway schema {name}, {:?} profile",
        wanted.profile
    );
    let served = match Bench::new(&place, wanted.profile).await {
        Ok(bench) => {
            let bench = Arc::new(bench);
            let served = serve(&bench, wanted.port).await;
            bench.close().await;
            served
        }
        Err(error) => Err(error),
    };
    place.leave().await?;
    served
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let line = format!("not started, or stopped by a failure: {error}\n");
            drop(std::io::Write::write_all(
                &mut std::io::stderr(),
                line.as_bytes(),
            ));
            ExitCode::FAILURE
        }
    }
}
