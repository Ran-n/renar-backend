/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.838429
+ Revised: 	2026/12/28 00:58:39.561590
*/

//! The people behind films and series.

use std::collections::HashMap;

use chrono::Utc;
use renar_model_titles::Credited;

use super::seen::SEEN_AGAIN;
use crate::{Result, Work};

/// What someone did for a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// They play in it.
    Cast,
    /// They made the film.
    Director,
    /// They thought the series up.
    Creator,
}

impl Role {
    const fn name(self) -> &'static str {
        match self {
            Self::Cast => "cast",
            Self::Director => "director",
            Self::Creator => "creator",
        }
    }
}

impl Work {
    /// The numbers of people by theirs at the film catalogue. New ones are made, and known ones
    /// take the name and the photo the catalogue has now. The cleanup keeps whoever was seen
    /// lately; who was today and hasn't changed is only read. They are written by number, so two
    /// answers with the same people wait for each other instead of blocking each other. Nobody may be
    /// named twice.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn see_people(&mut self, people: &[Credited]) -> Result<HashMap<i32, i32>> {
        let ids: Vec<i32> = people.iter().map(|one| one.tmdb_id).collect();
        let names: Vec<&str> = people.iter().map(|one| one.name.as_str()).collect();
        let photos: Vec<Option<&str>> = people
            .iter()
            .map(|one| one.profile_path.as_deref())
            .collect();
        let now = Utc::now();
        let see = "WITH given AS (
                SELECT * FROM unnest($1::int[], $2::text[], $3::text[]) AS given (key, name, photo)),
            known AS (SELECT key, id FROM given JOIN people ON tmdb_id = key
                WHERE last_seen_at >= $5 AND people.name = given.name
                    AND profile_path IS NOT DISTINCT FROM photo),
            written AS (INSERT INTO people (tmdb_id, name, profile_path, last_seen_at)
            SELECT key, name, photo, $4 FROM given WHERE key NOT IN (SELECT key FROM known) ORDER BY key
            ON CONFLICT (tmdb_id) DO UPDATE SET name = excluded.name,
                profile_path = excluded.profile_path, last_seen_at = excluded.last_seen_at
            RETURNING tmdb_id, id)
            SELECT key, id FROM known UNION ALL SELECT * FROM written";
        let see = sqlx::query_as(see)
            .bind(ids)
            .bind(names)
            .bind(photos)
            .bind(now)
            .bind(now - SEEN_AGAIN);
        let rows: Vec<(i32, i32)> = see.fetch_all(&mut *self.0).await?;
        Ok(rows.into_iter().collect())
    }

    /// Makes these the people of one role of a title, in this order. Nobody at all leaves those it
    /// has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_people(
        &mut self,
        (title, role): (i32, Role),
        people: &[Credited],
    ) -> Result<()> {
        if people.is_empty() {
            return Ok(());
        }
        let known = self.see_people(people).await?;
        let ids: Vec<Option<i32>> = people
            .iter()
            .map(|one| known.get(&one.tmdb_id).copied())
            .collect();
        let parts: Vec<Option<&str>> = people.iter().map(|one| one.character.as_deref()).collect();
        let clear = "DELETE FROM title_people WHERE title_id = $1 AND role = $2::personrole";
        let clear = sqlx::query(clear).bind(title).bind(role.name());
        clear.execute(&mut *self.0).await?;
        let add = "INSERT INTO title_people (title_id, role, person_id, character, position)
            SELECT $1, $2::personrole, person, part, place - 1
            FROM unnest($3::int[], $4::text[]) WITH ORDINALITY AS given (person, part, place)
            WHERE person IS NOT NULL ON CONFLICT DO NOTHING";
        let add = sqlx::query(add)
            .bind(title)
            .bind(role.name())
            .bind(ids)
            .bind(parts);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The file of someone's photo. None when they have none, or there is nobody.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn photo(&mut self, person: i32) -> Result<Option<String>> {
        let find = sqlx::query_scalar("SELECT profile_path FROM people WHERE id = $1");
        let found: Option<Option<String>> = find.bind(person).fetch_optional(&mut *self.0).await?;
        Ok(found.flatten())
    }
}
