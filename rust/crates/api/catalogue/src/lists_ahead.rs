/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 01:53:11.677038
+ Revised: 	2026/12/27 01:53:11.677038
*/

//! The lists of books most read, fetched before anybody asks: Open Library takes up to six seconds for one, and the
//! first reader after a start or after the kept answer ran out would wait for it. It keeps an
//! answer for six hours.

use std::time::Duration;

use renar_api_shared::App;
use renar_outside_open_library::Period;

/// How often both are asked for: before the six hours are over.
const EVERY: Duration = Duration::from_hours(5);
/// How long after a failure.
const AGAIN: Duration = Duration::from_mins(10);

/// Keeps both lists at hand, for as long as the server runs.
pub async fn keep_book_lists(app: App) {
    loop {
        let wait = if renew(&app).await { EVERY } else { AGAIN };
        tokio::time::sleep(wait).await;
    }
}

/// Whether both lists came.
async fn renew(app: &App) -> bool {
    let mut all = true;
    for period in Period::ALL {
        if let Err(error) = app.catalogues.open_library.renew_trending(period).await {
            tracing::warn!(
                "the list of books most read ({period:?}) can't be fetched ahead: {error}"
            );
            all = false;
        }
    }
    all
}
