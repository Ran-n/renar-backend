/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:55.334858
+ Revised: 	2026/12/25 17:09:55.334858
*/

//! People's own lists of titles, apart from how far they are with them.

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;
use sqlx::FromRow;

use crate::{Result, Work};

/// A list and how many titles it has.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct UserList {
    /// Its number.
    pub id: i32,
    /// Whose it is.
    pub user_id: i32,
    /// Its name.
    pub name: String,
    /// How many titles are in it.
    pub item_count: i64,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last renamed.
    pub updated_at: DateTime<Utc>,
}

/// A title in a list.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ListEntry {
    /// The number of its place in the list.
    pub id: i32,
    /// The title.
    pub title_id: i32,
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its name.
    pub title: String,
    /// Its poster, if it has one.
    pub poster_url: Option<String>,
    /// Where it stands.
    pub position: i32,
}

macro_rules! select_lists {
    () => {
        "SELECT id, user_id, name,
            (SELECT count(*) FROM list_items WHERE list_id = lists.id) AS item_count,
            created_at, updated_at FROM lists "
    };
}

impl Work {
    /// A page of someone's lists, newest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn user_lists(
        &mut self,
        user: i32,
        (limit, offset): (i64, i64),
    ) -> Result<Vec<UserList>> {
        let page = concat!(
            select_lists!(),
            "WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2 OFFSET $3"
        );
        let page = sqlx::query_as(page).bind(user).bind(limit).bind(offset);
        Ok(page.fetch_all(&mut *self.0).await?)
    }

    /// A list by its number, as a request gave it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn user_list(&mut self, id: i64) -> Result<Option<UserList>> {
        let find = concat!(select_lists!(), "WHERE id = $1::bigint::integer");
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Makes an empty list.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn make_list(&mut self, user: i32, name: &str) -> Result<i32> {
        let make = "INSERT INTO lists (user_id, name, created_at, updated_at)
            VALUES ($1, $2, $3, $3) RETURNING id";
        let make = sqlx::query_scalar(make)
            .bind(user)
            .bind(name)
            .bind(Utc::now());
        Ok(make.fetch_one(&mut *self.0).await?)
    }

    /// Gives a list a name. Its date of change moves only if the name did.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn rename_list(&mut self, list: i32, name: &str) -> Result<()> {
        let rename = "UPDATE lists SET name = $2, updated_at = $3
            WHERE id = $1 AND name IS DISTINCT FROM $2";
        let rename = sqlx::query(rename).bind(list).bind(name).bind(Utc::now());
        rename.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Deletes a list with what is in it. Hold it first ([`Work::lock_list`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_list(&mut self, list: i32) -> Result<()> {
        for delete in [
            "DELETE FROM list_items WHERE list_id = $1",
            "DELETE FROM lists WHERE id = $1",
        ] {
            sqlx::query(delete).bind(list).execute(&mut *self.0).await?;
        }
        Ok(())
    }

    /// What is in a list, in its order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn list_contents(&mut self, list: i32) -> Result<Vec<ListEntry>> {
        let contents = "SELECT list_items.id, titles.id AS title_id,
                titles.media_type::text AS kind, titles.title, titles.poster_url,
                list_items.position
            FROM list_items JOIN titles ON titles.id = title_id
            WHERE list_id = $1 ORDER BY list_items.position, list_items.id";
        let contents = sqlx::query_as(contents).bind(list);
        Ok(contents.fetch_all(&mut *self.0).await?)
    }

    /// Puts a title at the end of a list. None when it is in it already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_to_list(&mut self, list: i32, title: i32) -> Result<Option<i32>> {
        let add = "INSERT INTO list_items (list_id, title_id, position, created_at)
            VALUES ($1, $2,
                (SELECT coalesce(max(position), -1) + 1 FROM list_items WHERE list_id = $1), $3)
            ON CONFLICT ON CONSTRAINT uq_list_item DO NOTHING RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(list)
            .bind(title)
            .bind(Utc::now());
        Ok(add.fetch_optional(&mut *self.0).await?)
    }

    /// Takes a place out of a list. Whether it was one of its places.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn remove_from_list(&mut self, list: i32, item: i64) -> Result<bool> {
        let remove = "DELETE FROM list_items WHERE list_id = $1 AND id = $2::bigint::integer";
        let remove = sqlx::query(remove).bind(list).bind(item);
        Ok(remove.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Puts a list's places in this order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn reorder_list(&mut self, list: i32, items: &[i32]) -> Result<()> {
        let reorder = "UPDATE list_items SET position = given.place - 1
            FROM unnest($2::int[]) WITH ORDINALITY AS given (item, place)
            WHERE list_id = $1 AND list_items.id = given.item";
        let reorder = sqlx::query(reorder).bind(list).bind(items);
        reorder.execute(&mut *self.0).await?;
        Ok(())
    }
}
