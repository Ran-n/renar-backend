/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:34.890691
+ Revised: 	2026/12/26 00:47:28.103445
*/

//! Running another program, for a limited time.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::machine::{Done, Trouble};

/// How much of what a program complains about is logged, in characters.
const SHOWN: usize = 4000;

/// Runs a program to its end and gives what it wrote. It is killed when it takes too long, or when
/// nobody waits for it any more. What it complains of goes to the log only: the status, which
/// everyone may read, just says that it failed.
pub async fn run(mut command: Command, limit: Duration) -> Done<Vec<u8>> {
    let name = command.as_std().get_program().to_string_lossy();
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.to_owned();
    command.stdin(Stdio::null()).kill_on_drop(true);
    // Ctrl+C is for the updater, which then finishes what it began.
    #[cfg(unix)]
    command.process_group(0);
    let ended = tokio::time::timeout(limit, command.output()).await;
    let ended = ended.map_err(|_| {
        let seconds = limit.as_secs();
        Trouble(format!(
            "{name} took over {seconds} seconds and was stopped"
        ))
    })?;
    let ended = ended.map_err(|error| Trouble(format!("{name} can't be run: {error}")))?;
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
