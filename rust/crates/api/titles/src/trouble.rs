/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.181118
+ Revised: 	2026/12/25 16:38:34.115234
*/

//! Why a catalogue couldn't be asked, or what it says can't be kept.

use axum::http::StatusCode;
use renar_api_shared::ApiError;
use renar_outside_open_library::OpenLibraryError;
use renar_outside_tmdb::TmdbError;
use renar_outside_wikidata::WikidataUnavailable;
use renar_platform_database::Failure;

/// See the module.
#[derive(Debug)]
pub enum Trouble {
    /// The film catalogue gives no answer.
    Films(TmdbError),
    /// The book catalogue gives none.
    Books(OpenLibraryError),
    /// Wikidata gives none.
    Links(WikidataUnavailable),
    /// The title was deleted while its catalogue was asked.
    Gone,
    /// Something of the server's own failed.
    Own(ApiError),
}

impl From<TmdbError> for Trouble {
    fn from(error: TmdbError) -> Self {
        Self::Films(error)
    }
}

impl From<OpenLibraryError> for Trouble {
    fn from(error: OpenLibraryError) -> Self {
        Self::Books(error)
    }
}

impl From<WikidataUnavailable> for Trouble {
    fn from(error: WikidataUnavailable) -> Self {
        Self::Links(error)
    }
}

impl From<ApiError> for Trouble {
    fn from(error: ApiError) -> Self {
        Self::Own(error)
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        Self::Own(failure.into())
    }
}

/// The answer a caller gets for it.
impl From<Trouble> for ApiError {
    fn from(trouble: Trouble) -> Self {
        let (status, reason) = match trouble {
            Trouble::Own(error) => return error,
            Trouble::Films(TmdbError::NotConfigured) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "The film catalog is not configured",
            ),
            Trouble::Films(TmdbError::Unavailable) => {
                (StatusCode::BAD_GATEWAY, "The film catalog is unavailable")
            }
            Trouble::Books(OpenLibraryError::Unavailable) => {
                (StatusCode::BAD_GATEWAY, "The book catalog is unavailable")
            }
            Trouble::Links(WikidataUnavailable) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Adaptations are unavailable right now",
            ),
            Trouble::Gone
            | Trouble::Films(TmdbError::NotFound)
            | Trouble::Books(OpenLibraryError::NotFound) => (StatusCode::NOT_FOUND, "Not found"),
        };
        Self::Refused(status, reason)
    }
}

impl Trouble {
    /// Only the server's own failures; a catalogue's is logged as `what`, for work that goes on
    /// without its answer.
    ///
    /// # Errors
    ///
    /// The server's own failure.
    pub fn pass_over(self, what: &str) -> Result<(), ApiError> {
        if let Self::Own(error) = self {
            return Err(error);
        }
        tracing::warn!("{what} waits for another time: {self:?}");
        Ok(())
    }
}
