/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:43.042024
+ Revised: 	2026/12/28 00:59:43.042024
*/

//! Counting tables of millions of rows from a part of them. A page of the panel would wait for the
//! whole of each.

use crate::{Result, Work};

/// How many rows of a table are read about. One with no more is read whole, and its count is exact.
const READ: f32 = 50_000.0;

/// How much of each table is read, in percent, in the order they were asked for.
pub(super) struct Shares(Vec<f32>);

impl Shares {
    pub(super) fn of(&self, table: usize) -> f32 {
        self.0.get(table).copied().unwrap_or(100.0)
    }

    /// Whether any is read only in part, so that what is counted is about right and no more.
    pub(super) fn is_partial(&self) -> bool {
        self.0.iter().any(|share| *share < 100.0)
    }
}

fn share(rows: f32) -> f32 {
    if rows > READ {
        READ / rows * 100.0
    } else {
        100.0
    }
}

impl Work {
    /// The shares of these tables, by how many rows the database thinks each has.
    pub(super) async fn shares(&mut self, tables: &[&str]) -> Result<Shares> {
        let sizes = "SELECT coalesce(reltuples, 0) FROM unnest($1::text[]) WITH ORDINALITY AS given (name, place)
            LEFT JOIN pg_class ON pg_class.oid = to_regclass(name) ORDER BY place";
        let sizes = sqlx::query_scalar(sizes).bind(tables);
        let sizes: Vec<f32> = sizes.fetch_all(&mut *self.0).await?;
        Ok(Shares(sizes.into_iter().map(share).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn a_small_table_is_read_whole_and_a_large_one_in_part() {
        // One that was never looked at has -1 rows.
        for rows in [-1.0, 0.0, 50_000.0] {
            assert!((share(rows) - 100.0).abs() < f32::EPSILON, "{rows}");
        }
        assert!((share(5_000_000.0) - 1.0).abs() < 0.001);
    }
}
