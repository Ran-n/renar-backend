/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.066093
+ Revised: 	2026/12/25 19:45:12.704662
*/

//! The reviews, for an account that may write any. One it has of the same title stays.

use renar_platform_database::transfers::RestoredReview;

use super::Import;
use crate::refusal::Refusal;
use crate::rows::Rows;
use crate::tally::Tally;
use crate::values::{LONGEST_REVIEW, Row, rating, text, written};

fn review(row: &Row) -> Option<RestoredReview> {
    let text = text(row.get("text"), LONGEST_REVIEW);
    let rating = rating(row.get("rating"))?;
    let (written, edited) = written(row);
    (!text.is_empty()).then_some(RestoredReview {
        text,
        rating,
        written,
        edited,
    })
}

async fn import_row(
    import: &mut Import<'_>,
    row: &Row,
    dropped: &mut Tally,
) -> Result<(), Refusal> {
    let title = match review(row) {
        Some(review) => {
            let title = import.named_title(row, dropped).await?;
            title.map(|title| (title, review))
        }
        None => None,
    };
    let Some((title, review)) = title else {
        dropped.drop_one("reviews without a usable title, text or rating");
        import.summary.reviews_skipped += 1;
        return Ok(());
    };
    let mut work = import.begin().await?;
    import.require_account(&mut work).await?;
    let title = title.title(&mut work).await?.id;
    let is_new = work.restore_review((import.user, title), &review).await?;
    work.commit().await?;
    import.summary.reviews += usize::from(is_new);
    Ok(())
}

/// Restores the reviews.
pub async fn restore(import: &mut Import<'_>, rows: &mut Rows) -> Result<(), Refusal> {
    import.reporter.stage("Importing reviews", rows.count());
    let mut dropped = Tally::default();
    let may_review = import.begin().await?.may_review(import.user).await?;
    if !may_review {
        let reason = "reviews of an account that isn't a reviewer";
        dropped.drop_some(reason, rows.count());
        import.summary.reviews_skipped += rows.count();
        dropped.log(import.user, "reviews");
        return Ok(());
    }
    let mut done = 0;
    while let Some(row) = rows.read()? {
        import_row(import, &row, &mut dropped).await?;
        done += 1;
        import.reporter.done(done);
    }
    dropped.log(import.user, "reviews");
    Ok(())
}
