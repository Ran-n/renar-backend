/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.001666
+ Revised: 	2026/12/28 08:29:12.127615
*/

//! Where someone is with a title.
//!
//! A series that goes on is never finished: whoever has seen all there is stays "watching", since
//! more is coming. Only an ended series, a film or a book can be completed.

/// Where someone is with a title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    /// They mean to.
    #[default]
    WantToWatch,
    /// They are at it.
    Watching,
    /// They finished.
    Completed,
    /// They stopped for now.
    Paused,
    /// They stopped for good.
    Dropped,
}

impl Status {
    /// Their names, in answers and in the database. A refusal lists them in this order.
    pub const NAMED: [(&'static str, Self); 5] = [
        ("want_to_watch", Self::WantToWatch),
        ("watching", Self::Watching),
        ("paused", Self::Paused),
        ("completed", Self::Completed),
        ("dropped", Self::Dropped),
    ];

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::WantToWatch => "want_to_watch",
            Self::Watching => "watching",
            Self::Completed => "completed",
            Self::Paused => "paused",
            Self::Dropped => "dropped",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let named = Self::NAMED.iter().find(|(known, _)| *known == name);
        named.map(|(_, status)| *status)
    }
}

/// A status the database names that this server doesn't know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownStatus(String);

impl std::fmt::Display for UnknownStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no status is called {:?}", self.0)
    }
}

impl std::error::Error for UnknownStatus {}

impl TryFrom<String> for Status {
    type Error = UnknownStatus;

    fn try_from(name: String) -> Result<Self, UnknownStatus> {
        Self::named(&name).ok_or(UnknownStatus(name))
    }
}

/// Whether a series is over, by what the film catalogue says of it. When it says nothing it counts
/// as over, or nobody could finish a series it doesn't know.
#[must_use]
pub fn has_ended(show_status: Option<&str>) -> bool {
    matches!(show_status, None | Some("" | "Ended" | "Canceled"))
}

/// Why a status is looked at again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Its owner marked an episode.
    Marking,
    /// Its owner took the mark off one.
    Unmarking,
    /// The catalogue says something else of the series now. A series its owner called finished
    /// without counting episodes stays so.
    Catalogue,
}

/// How far someone is with a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The status until now.
    pub status: Status,
    /// How many episodes they saw.
    pub watched: i32,
    /// How many of those were specials, which finishing a series doesn't take.
    pub specials: i32,
    /// How many were regular ones that their catalogue doesn't list, or not any more. They don't stand
    /// for one that is still to see.
    pub unlisted: i32,
    /// How many there are to see, if that is known.
    pub total: Option<i32>,
    /// Whether it is a series that goes on.
    pub is_airing: bool,
}

impl Standing {
    /// Whether every episode there is to see was seen. What was finished isn't opened again because
    /// its catalogue numbers it in another way now, but it is when its owner takes a mark off: an
    /// episode that isn't listed can't stand for that one.
    #[must_use]
    pub fn has_seen_all(&self, cause: Cause) -> bool {
        let unlisted = match (self.status, cause) {
            (Status::Completed, Cause::Marking | Cause::Catalogue) => 0,
            _ => self.unlisted,
        };
        let total = self.total.filter(|total| *total != 0);
        total.is_some_and(|total| self.watched - self.specials - unlisted >= total)
    }

    /// The status that fits.
    #[must_use]
    pub fn settled(&self, cause: Cause) -> Status {
        let total = self.total.filter(|total| *total != 0);
        if self.has_seen_all(cause) {
            return self.caught_up();
        }
        let is_refresh = cause == Cause::Catalogue;
        let is_own_word = is_refresh && self.watched == 0 && !self.is_airing;
        match self.status {
            Status::Completed if total.is_some() && !is_own_word => {
                if self.watched > 0 || is_refresh {
                    Status::Watching
                } else {
                    Status::WantToWatch
                }
            }
            Status::WantToWatch if self.watched > 0 => Status::Watching,
            status => status,
        }
    }

    /// The status of someone who saw every episode there is.
    #[must_use]
    pub const fn caught_up(&self) -> Status {
        match self.status {
            _ if !self.is_airing => Status::Completed,
            Status::Completed | Status::WantToWatch => Status::Watching,
            status => status,
        }
    }
}
