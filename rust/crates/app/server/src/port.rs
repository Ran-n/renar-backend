/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.727707
+ Revised: 	2026/12/25 20:36:56.776039
*/

//! The port: takes connections while there is a place for them.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::serve::Listener;
use tokio::net::TcpListener;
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
    pub(crate) async fn open(address: SocketAddr) -> io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(address).await?,
            places: Places::default(),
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

impl Listener for Port {
    type Io = Steady;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Steady, SocketAddr) {
        loop {
            let (caller, from) = Listener::accept(&mut self.listener).await;
            match self.places.take(from.ip()) {
                Some(place) => return (Steady::new(caller, place), from),
                None => self.say_refused(from),
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.local_addr()
    }
}
