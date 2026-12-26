/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:34.890691
+ Revised: 	2026/12/26 01:58:44.643751
*/

//! Running another program, for a limited time.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::machine::{Done, Trouble};

/// How much of what a program complains about is logged, in characters.
const SHOWN: usize = 4000;

/// Where a program reads and writes.
pub struct Streams {
    /// What it reads.
    pub input: Stdio,
    /// Where it writes; only what goes to a pipe is given back.
    pub output: Stdio,
}

/// [`run_between`], with nothing to read.
pub async fn run(command: Command, limit: Duration) -> Done<Vec<u8>> {
    let streams = Streams {
        input: Stdio::null(),
        output: Stdio::piped(),
    };
    run_between(command, streams, limit).await
}

/// Runs a program to its end and gives what it wrote. It is killed when it takes too long, or when
/// nobody waits for it any more. What it complains of goes to the log only: the status, which
/// everyone may read, just says that it failed.
pub async fn run_between(mut command: Command, streams: Streams, limit: Duration) -> Done<Vec<u8>> {
    let name = command.as_std().get_program().to_string_lossy();
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.to_owned();
    command.stdin(streams.input).stdout(streams.output);
    command.stderr(Stdio::piped()).kill_on_drop(true);
    // Ctrl+C is for the updater, which then finishes what it began.
    #[cfg(unix)]
    command.process_group(0);
    let running = command
        .spawn()
        .map_err(|error| Trouble(format!("{name} can't be run: {error}")))?;
    drop(command);
    let ended = tokio::time::timeout(limit, running.wait_with_output()).await;
    let ended = ended.map_err(|_| {
        let seconds = limit.as_secs();
        Trouble(format!(
            "{name} took over {seconds} seconds and was stopped"
        ))
    })?;
    let ended = ended.map_err(Trouble::of)?;
    let complaint = String::from_utf8_lossy(&ended.stderr);
    let complaint: String = complaint.trim().chars().take(SHOWN).collect();
    if !complaint.is_empty() {
        tracing::info!("{name}: {complaint}");
    }
    if ended.status.success() {
        return Ok(ended.stdout);
    }
    let status = ended.status;
    Err(Trouble(format!("{name} failed ({status})")))
}
