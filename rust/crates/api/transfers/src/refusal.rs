/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.092346
+ Revised: 	2026/12/28 04:41:24.785311
*/

//! Why a file isn't imported.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, GaveWay};
use renar_api_titles::Trouble;
use renar_platform_database::Failure;

/// The answer when an import can't begin for a reason of the server's own.
pub const NOT_STARTED: &str = "The import could not be started. Please try again shortly.";
const FAILED: &str = "Import failed due to an internal error. Please try again or contact support.";

/// Why a file isn't imported, or not to its end.
#[derive(Debug)]
pub enum Refusal {
    /// It unpacks to more than an import reads.
    TooLarge,
    /// It isn't the kind of file it should be, or a damaged one.
    Damaged,
    /// It names one file twice: no exporter does, and which of the two counts would be chance.
    Repeated,
    /// It is an export of Renar's in a form that is no longer read.
    OldForm,
    /// The account was deleted meanwhile.
    AccountGone,
    /// The account was banned meanwhile.
    AccountBanned,
    /// The server is stopping.
    Stopping,
    /// Something of the server's own failed.
    Own(ApiError),
}

impl Refusal {
    /// What its uploader is told. None for a failure of the server's own, which is for the log.
    #[must_use]
    pub const fn told(&self) -> Option<&'static str> {
        match self {
            Self::TooLarge => Some("This file is too large to import."),
            Self::Damaged => Some("This file is damaged and can't be read."),
            Self::Repeated => Some("This file is damaged: it holds the same file twice."),
            Self::OldForm => {
                Some("This export is from an older version of Renar and can't be imported")
            }
            Self::AccountGone => Some("This account no longer exists."),
            Self::AccountBanned => Some("This account has been banned."),
            Self::Stopping | Self::Own(_) => None,
        }
    }

    /// Whether nothing more of a file can be imported, whatever else is in it.
    #[must_use]
    pub const fn is_of_the_account(&self) -> bool {
        matches!(self, Self::AccountGone | Self::AccountBanned)
    }

    /// What the status of an import that ended with it says.
    #[must_use]
    pub const fn outcome(&self) -> &'static str {
        match self.told() {
            Some(told) => told,
            None => FAILED,
        }
    }
}

impl GaveWay for Refusal {
    fn gave_way(&self) -> bool {
        matches!(self, Self::Own(error) if error.gave_way())
    }
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Own(error)
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Own(failure.into())
    }
}

impl From<Trouble> for Refusal {
    fn from(trouble: Trouble) -> Self {
        Self::Own(trouble.into())
    }
}

/// A failure of the disk, named by what couldn't be done.
pub fn disk(doing: &'static str) -> impl Fn(std::io::Error) -> Refusal {
    move |error| Refusal::Own(ApiError::Crash(format!("{doing}: {error}")))
}

/// What an entry is refused with that came or went while an import looked at it.
pub fn raced() -> Refusal {
    let what = "an entry changed hands while it was imported";
    Refusal::Own(ApiError::Crash(what.to_owned()))
}

/// The answer to an upload that isn't taken.
impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        let status = match refusal {
            Refusal::Own(error) => return error,
            Refusal::Stopping => {
                return Self::Refused(StatusCode::SERVICE_UNAVAILABLE, NOT_STARTED);
            }
            Refusal::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::Refused(status, refusal.told().unwrap_or(NOT_STARTED))
    }
}
