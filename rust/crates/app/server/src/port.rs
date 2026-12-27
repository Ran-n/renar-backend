/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.727707
+ Revised: 	2026/12/27 18:12:53.411181
*/

//! The port: takes connections while there is a place for them.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

use crate::places::Places;
use crate::stalled::Steady;

/// How often the log says at most that connections are refused.
const SAY_AGAIN: Duration = Duration::from_mins(1);

/// An open port.
pub struct Port {
    listener: TcpListener,
    places: Places,
    said: Option<Instant>,
}

impl Port {
    pub(crate) async fn open(address: SocketAddr, most: u32) -> io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(address).await?,
            places: Places::new(most),
            said: None,
        })
    }

    /// Where it is.
    ///
    /// # Errors
    ///
    /// When the system doesn't say.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    fn say_refused(&mut self, from: SocketAddr) {
        if self.said.is_none_or(|said| said.elapsed() >= SAY_AGAIN) {
            self.said = Some(Instant::now());
            tracing::warn!("too many connections are open: one from {from} is refused");
        }
    }
}

/// Lets every piece of an answer leave at once. Otherwise the last one waits up to 40 ms for the
/// caller to confirm the one before.
fn hurry(caller: &TcpStream, from: SocketAddr) {
    if let Err(error) = caller.set_nodelay(true) {
        tracing::debug!("{from} may get its answers late: {error}");
    }
}

impl Listener for Port {
    type Io = Steady;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Steady, SocketAddr) {
        loop {
            let (caller, from) = Listener::accept(&mut self.listener).await;
            match self.places.take(from.ip()) {
                Some(place) => {
                    hurry(&caller, from);
                    return (Steady::new(caller, place), from);
                }
                None => self.say_refused(from),
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.local_addr()
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[tokio::test]
    async fn what_is_sent_leaves_at_once() {
        let port = Port::open((Ipv4Addr::LOCALHOST, 0).into(), 1).await;
        let mut port = port.expect("a port");
        let address = port.local_addr().expect("an address");
        let (caller, (taken, _)) = tokio::join!(TcpStream::connect(address), port.accept());
        assert!(caller.is_ok());
        assert!(taken.caller().nodelay().expect("a setting"));
    }
}
