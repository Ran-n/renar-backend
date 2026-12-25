/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.064648
+ Revised: 	2026/12/25 16:38:50.257420
*/

//! The places people watch at: streaming services, and those of
//! [`renar_model_titles::OWN_SERVICES`].

use sqlx::FromRow;

use crate::{Result, Work};

/// A streaming service.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct StreamingService {
    /// Its number at the film catalogue, or Renar's own for a place that isn't there.
    pub id: i32,
    /// Its name.
    pub name: String,
    /// The file of its logo.
    pub logo_path: Option<String>,
}

impl Work {
    /// Those stored since someone named them, by name.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn stored_services(&mut self) -> Result<Vec<StreamingService>> {
        let list = "SELECT id, name, logo_path FROM streaming_providers ORDER BY name";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
    }

    /// One of them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn stored_service(&mut self, id: i32) -> Result<Option<StreamingService>> {
        let find = "SELECT id, name, logo_path FROM streaming_providers WHERE id = $1";
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Stores one. If it is there it stays as it is.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn store_service(&mut self, service: &StreamingService) -> Result<()> {
        let store = "INSERT INTO streaming_providers (id, name, logo_path) VALUES ($1, $2, $3)
            ON CONFLICT (id) DO NOTHING";
        let store = sqlx::query(store)
            .bind(service.id)
            .bind(&service.name)
            .bind(&service.logo_path);
        store.execute(&mut *self.0).await?;
        Ok(())
    }
}
