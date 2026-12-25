/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.151363
+ Revised: 	2026/12/25 20:06:21.447094
*/

//! `admin-unban`: for whoever locked themselves out.

use std::net::IpAddr;

use super::{Called, Command, Said, needed, wrong};

pub const COMMANDS: &[Command] = &[Command {
    name: "admin-unban",
    takes: "IP",
    about: "Lift every ban on an IP address.",
    work: |called| Box::pin(lift(called)),
}];

async fn lift(called: Called) -> Said {
    let [ip] = called.at_most()?;
    let given = needed("ip", ip)?;
    let ip: IpAddr = given
        .parse()
        .map_err(|_| wrong(format!("not an IP address: '{given}'")))?;
    let lifted = called.app.database.lift_bans(&ip.to_string()).await?;
    let (bans, strikes) = (lifted.bans, lifted.strikes);
    if bans + strikes == 0 {
        return Ok(format!("{ip} has no ban or strike recorded."));
    }
    tracing::info!(
        "admin=shell unbanned ip={ip} ({bans} permanent ban(s), {strikes} strike record(s))"
    );
    Ok(format!(
        "Lifted {bans} permanent ban(s) and {strikes} strike record(s) for {ip}.\n\
         Restart the server so it forgets its in-memory copy of the ban \
         (prod: sudo systemctl restart renar-backend)."
    ))
}
