/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.596247
+ Revised: 	2026/12/25 14:35:51.596247
*/

//! `renar-server [--host ADDRESS] [--port NUMBER]`: the server. Everything else is set in the
//! environment, see `docs/environment-variables.md`.

use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::ExitCode;

use renar_platform_logging::start;
use renar_platform_settings::{Env, LogLevel, Settings};
use renar_server::{listen, prepare, serve};
use tracing::level_filters::LevelFilter;

/// Every interface: phones on the same network reach the server too.
const HOST: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
const PORT: u16 = 8000;

fn address(mut given: impl Iterator<Item = String>) -> Result<SocketAddr, String> {
    let mut address = SocketAddr::new(HOST, PORT);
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
                    "{name} isn't an option: there are --host and --port"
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

async fn run(settings: Settings, address: SocketAddr) -> Result<(), Box<dyn Error>> {
    let app = prepare(settings).await?;
    let port = listen(address).await?;
    tracing::info!("listening on http://{address}");
    Ok(serve(app, port, told_to_stop()).await?)
}

fn begin() -> Result<(), Box<dyn Error>> {
    let address = address(std::env::args().skip(1))?;
    let root = std::env::current_dir()?;
    let settings = Settings::read(Env::of_process(), &root)?;
    start(level(settings.log_level), &root.join(Path::new("logs")))?;
    let threads = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    threads
        .block_on(run(settings, address))
        .inspect_err(|error| {
            tracing::error!("not starting, or stopped by a failure: {error}");
        })
}

fn main() -> ExitCode {
    match begin() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Also when logging itself couldn't start.
            drop(std::io::Write::write_all(
                &mut std::io::stderr(),
                format!("renar-server: {error}\n").as_bytes(),
            ));
            ExitCode::FAILURE
        }
    }
}
