/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:23:04.076566
+ Revised: 	2026/12/27 23:59:16.582888
*/

//! Someone who changes something. What they do doesn't know who asked for it: a request of the
//! panel and a command of the operator do the same, and the log says the same of both.
//!
//! Each area has its own part of [`Acting`], beside its pages. Whether they may is asked before,
//! by the panel's door ([`crate::route`]); a command is the operator's own.

use std::fmt;

use renar_api_shared::App;

/// Who acts, and on which server.
#[derive(Clone, Copy)]
pub struct Acting<'a> {
    /// The server's parts.
    pub app: &'a App,
    /// Who they are.
    pub who: Actor<'a>,
}

/// Whoever acts. The decisions they take have their name; the log has their account's number, as it
/// never has a name, and what a command of the operator is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor<'a> {
    /// Their account; none for the operator.
    pub id: Option<i32>,
    /// Their name.
    pub name: &'a str,
}

impl fmt::Display for Actor<'_> {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.id {
            Some(id) => id.fmt(to),
            None => self.name.fmt(to),
        }
    }
}

/// Which way something is switched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// It is there.
    On,
    /// It isn't.
    Off,
}

impl Switch {
    /// As the panel's forms send it: anything but `1` is off.
    pub(crate) fn sent(value: &str) -> Self {
        if value == "1" { Self::On } else { Self::Off }
    }

    /// Whether it is on.
    #[must_use]
    pub fn is_on(self) -> bool {
        self == Self::On
    }
}
