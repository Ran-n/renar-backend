/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.808108
+ Revised: 	2026/12/25 16:38:33.649029
*/

//! The title a request names: by its number, or by its kind and name when no catalogue knows it.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App};
use renar_model_titles::Kind;
use renar_platform_database::{Identity, Title, TitleSpec, Work};

const NOT_FOUND: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");
const UNNAMED: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Provide title_id, or media_type and title",
);
const OTHER_KIND: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "That title is of another media type",
);

/// See the module.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedTitle {
    /// Its number.
    pub id: Option<i32>,
    /// Its kind.
    pub kind: Option<Kind>,
    /// Its name.
    pub name: Option<String>,
}

impl NamedTitle {
    fn check(&self, title: Title) -> Result<Title, ApiError> {
        if self.kind.is_some_and(|kind| kind != title.kind) {
            return Err(OTHER_KIND);
        }
        Ok(title)
    }

    fn by_name(&self) -> Result<(Kind, &str), ApiError> {
        let name = self.name.as_deref().filter(|name| !name.is_empty());
        self.kind.zip(name).ok_or(UNNAMED)
    }

    /// The title; none when nobody has made one of that name yet.
    ///
    /// # Errors
    ///
    /// When the number names none or one of another kind, or the request names nothing.
    pub async fn find(&self, app: &App) -> Result<Option<Title>, ApiError> {
        let mut work = app.database.begin().await?;
        if let Some(id) = self.id {
            let title = work.resolve_title(id).await?.ok_or(NOT_FOUND)?;
            return self.check(title).map(Some);
        }
        let (kind, name) = self.by_name()?;
        Ok(work.find_title(kind, Identity::Name(name)).await?)
    }

    /// The title, held ([`Work::lock_title`]) for something that will point at it. One named by its
    /// name is made if it is new.
    ///
    /// # Errors
    ///
    /// The same.
    pub async fn hold(&self, work: &mut Work) -> Result<Title, ApiError> {
        if let Some(id) = self.id {
            let title = hold_title(work, id).await?;
            return self.check(title);
        }
        let (kind, name) = self.by_name()?;
        let spec = TitleSpec {
            kind,
            title: name.to_owned(),
            ..TitleSpec::default()
        };
        Ok(work.find_or_create_title(&spec).await?)
    }
}

/// The title a number stands for today, held for something that will point at it.
///
/// # Errors
///
/// When there is none any more.
pub async fn hold_title(work: &mut Work, id: i32) -> Result<Title, ApiError> {
    let title = work.resolve_title(id).await?.ok_or(NOT_FOUND)?;
    work.lock_title(title.id).await?.ok_or(NOT_FOUND)
}
