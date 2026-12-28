/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:59.386382
+ Revised: 	2026/12/28 04:41:21.355890
*/

//! Why a request of the panel ends early.

use axum::response::Response;
use renar_api_shared::{Answer, ApiError, GaveWay};
use renar_platform_database::Failure;

/// An answer given in place of the route's.
pub enum Stop {
    /// A page, or the way to another.
    Page(Box<Response>),
    /// An error in JSON, as everywhere else in the server.
    Error(ApiError),
}

/// What a route of the panel gives.
pub type Shown = Result<Response, Stop>;

impl From<ApiError> for Stop {
    fn from(error: ApiError) -> Self {
        Self::Error(error)
    }
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self::Error(failure.into())
    }
}

impl From<Response> for Stop {
    fn from(page: Response) -> Self {
        Self::Page(Box::new(page))
    }
}

impl GaveWay for Stop {
    fn gave_way(&self) -> bool {
        matches!(self, Self::Error(error) if error.gave_way())
    }
}

/// Both are answers to whoever asked.
pub fn answered(shown: Shown) -> Answer {
    match shown {
        Ok(page) => Ok(page),
        Err(Stop::Page(page)) => Ok(*page),
        Err(Stop::Error(error)) => Err(error),
    }
}
