/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.748688
+ Revised: 	2026/12/25 16:38:50.010855
*/

//! The genres of titles and the authors of books.

use renar_model_titles::{Author, distinct_authors, distinct_genres};
use sqlx::FromRow;

use crate::{Failure, Result, Work};

/// A row of [`Work::author_id`].
#[derive(FromRow)]
struct AuthorRow {
    id: i32,
    name: String,
}

impl Work {
    /// The genres of a title, by name.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn genres(&mut self, title: i32) -> Result<Vec<String>> {
        let list = "SELECT name FROM genres JOIN title_genres ON genre_id = id
            WHERE title_id = $1 ORDER BY name";
        let list = sqlx::query_scalar(list).bind(title);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The numbers of genres, each made if it is new.
    pub(crate) async fn genre_ids(&mut self, names: &[String]) -> Result<Vec<i32>> {
        let mut ids = Vec::new();
        for name in distinct_genres(names) {
            ids.push(self.genre_id(&name).await?);
        }
        Ok(ids)
    }

    async fn genre_id(&mut self, name: &str) -> Result<i32> {
        let find = || sqlx::query_scalar("SELECT id FROM genres WHERE name = $1").bind(name);
        if let Some(id) = find().fetch_optional(&mut *self.0).await? {
            return Ok(id);
        }
        let add =
            "INSERT INTO genres (name) VALUES ($1) ON CONFLICT (name) DO NOTHING RETURNING id";
        let made = sqlx::query_scalar(add).bind(name);
        match made.fetch_optional(&mut *self.0).await? {
            Some(id) => Ok(id),
            // Another request made it since.
            None => Ok(find().fetch_one(&mut *self.0).await?),
        }
    }

    pub(crate) async fn link_genres(&mut self, title: i32, genres: &[i32]) -> Result<()> {
        let link = "INSERT INTO title_genres (title_id, genre_id) SELECT $1, unnest($2::int[])
            ON CONFLICT DO NOTHING";
        let link = sqlx::query(link).bind(title).bind(genres);
        link.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Makes these the genres of a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_genres(&mut self, title: i32, names: &[String]) -> Result<()> {
        let genres = self.genre_ids(names).await?;
        let unlink = "DELETE FROM title_genres WHERE title_id = $1 AND genre_id <> ALL($2)";
        let unlink = sqlx::query(unlink).bind(title).bind(&genres);
        unlink.execute(&mut *self.0).await?;
        self.link_genres(title, &genres).await
    }

    /// The authors of a book, in their order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn authors(&mut self, title: i32) -> Result<Vec<String>> {
        let list = "SELECT name FROM authors JOIN title_authors ON author_id = id
            WHERE title_id = $1 ORDER BY position";
        let list = sqlx::query_scalar(list).bind(title);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    async fn find_author(&mut self, author: &Author) -> Result<Option<AuthorRow>> {
        let find = match &author.open_library_id {
            Some(id) => {
                sqlx::query_as("SELECT id, name FROM authors WHERE openlibrary_author_id = $1")
                    .bind(id)
            }
            None => sqlx::query_as(
                "SELECT id, name FROM authors WHERE openlibrary_author_id IS NULL AND name = $1",
            )
            .bind(&author.name),
        };
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The number of an author, made if new. A known one takes the name the catalogue has now.
    async fn author_id(&mut self, author: &Author) -> Result<i32> {
        if let Some(found) = self.find_author(author).await? {
            if author.open_library_id.is_some() && found.name != author.name {
                let rename = sqlx::query("UPDATE authors SET name = $2 WHERE id = $1");
                let rename = rename.bind(found.id).bind(&author.name);
                rename.execute(&mut *self.0).await?;
            }
            return Ok(found.id);
        }
        let add = "INSERT INTO authors (name, openlibrary_author_id) VALUES ($1, $2)
            ON CONFLICT DO NOTHING RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(&author.name)
            .bind(&author.open_library_id);
        if let Some(id) = add.fetch_optional(&mut *self.0).await? {
            return Ok(id);
        }
        let found = self.find_author(author).await?;
        found.map(|found| found.id).ok_or_else(Failure::lost_race)
    }

    /// Makes these the authors of a book, in this order. Without one that can be used it keeps
    /// those it has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_authors(&mut self, title: i32, authors: &[Author]) -> Result<()> {
        let mut ids: Vec<i32> = Vec::new();
        for author in distinct_authors(authors) {
            let id = self.author_id(&author).await?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Ok(());
        }
        let unlink = sqlx::query("DELETE FROM title_authors WHERE title_id = $1").bind(title);
        unlink.execute(&mut *self.0).await?;
        let link = "INSERT INTO title_authors (title_id, author_id, position)
            SELECT $1, author, place - 1
            FROM unnest($2::int[]) WITH ORDINALITY AS given (author, place)";
        let link = sqlx::query(link).bind(title).bind(&ids);
        link.execute(&mut *self.0).await?;
        Ok(())
    }
}
