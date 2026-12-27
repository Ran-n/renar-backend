/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.596247
+ Revised: 	2026/12/27 18:12:53.311483
*/

//! `renar-server [--host ADDRESS] [--port NUMBER]`: the server. Everything is set in the
//! environment, these two also here; see `docs/environment-variables.md`. With the name of a command first, it does
//! that instead: `renar-server site-task title_gc off`.

mod command;
mod own;
mod units;
mod update;

use std::error::Error;
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

use renar_platform_logging::start;
use renar_platform_settings::{Env, LogLevel, Settings};
use renar_server::{Certificate, listen, prepare, serve};
use renar_upkeep::tasks;
use tracing::level_filters::LevelFilter;

/// Where to listen: as set, unless it is said here.
fn address(mut given: impl Iterator<Item = String>, set: SocketAddr) -> Result<SocketAddr, String> {
    let mut address = set;
    while let Some(name) = given.next() {
        let value = given
            .next()
            .ok_or_else(|| format!("{name} needs a value"))?;
        let wrong = || format!("{name} can't be {value}");
        match name.as_str() {
            "--host" => address.set_ip(value.parse().map_err(|_| wrong())?),
            "--port" => address.set_port(value.parse().map_err(|_| wrong())?),
            _ => {
                return Err(format!(
                    "{name} isn't an option: there are --host and --port, or a command first:\n{}",
                    command::list()
                ));
            }
        }
    }
    Ok(address)
}

const fn level(level: LogLevel) -> LevelFilter {
    match level {
        LogLevel::Debug => LevelFilter::DEBUG,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Warning => LevelFilter::WARN,
        LogLevel::Error | LogLevel::Critical => LevelFilter::ERROR,
    }
}

/// Ends when the server is told to: Ctrl+C, or the service manager's SIGTERM.
async fn told_to_stop() {
    let interrupted = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!("Ctrl+C can't be heard: {error}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let ended = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut signal) => drop(signal.recv().await),
            Err(error) => {
                tracing::error!("SIGTERM can't be heard: {error}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let ended = std::future::pending::<()>();
    tokio::select! {
        () = interrupted => {}
        () = ended => {}
    }
    tracing::info!("stopping");
}

async fn run(
    (settings, certificate): (Settings, Option<Certificate>),
    address: SocketAddr,
) -> Result<(), Box<dyn Error>> {
    let app = prepare(settings).await?;
    let port = listen(address, app.settings.max_connections).await?;
    if let Some(certificate) = certificate {
        tracing::info!("listening on https://{address}");
        let port = certificate.guard(port);
        return Ok(serve(app, (port, tasks()), told_to_stop()).await?);
    }
    tracing::info!("listening on http://{address}");
    Ok(serve(app, (port, tasks()), told_to_stop()).await?)
}

fn begin(given: Vec<String>, root: &Path) -> Result<(), Box<dyn Error>> {
    let settings = Settings::read(Env::of_process(), root)?;
    let address = address(given.into_iter(), settings.listen)?;
    // Let go last, once nothing logs any more.
    let _writing = start(level(settings.log_level), &root.join(Path::new("logs")))?;
    let threads = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    threads
        .block_on(async { run((settings, Certificate::of(root)?), address).await })
        .inspect_err(|error| {
            tracing::error!("not starting, or stopped by a failure: {error}");
        })
}

fn failed(error: &dyn Error) -> ExitCode {
    // Also when logging itself couldn't start.
    let text = format!("renar-server: {error}\n");
    drop(std::io::Write::write_all(
        &mut std::io::stderr(),
        text.as_bytes(),
    ));
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let root = match std::env::current_dir() {
        Ok(root) => root,
        Err(error) => return failed(&error),
    };
    let mut given: Vec<String> = std::env::args().skip(1).collect();
    if given.first().is_some_and(|first| !first.starts_with("--")) {
        let name = given.remove(0);
        return command::run(&name, given, &root);
    }
    match begin(given, &root) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failed(error.as_ref()),
    }
}
