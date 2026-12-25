/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.654913
+ Revised: 	2026/12/25 18:37:27.654913
*/

//! Work that must not be left half done.

use renar_api_shared::App;
use tokio::sync::oneshot;

/// Does something to its end, also when the task that asked for it is stopped meanwhile: the
/// server waits a moment for it, as it does for an e-mail. For what changes the database and the
/// disk together. None when it panicked.
pub async fn to_its_end<T: Send + 'static>(
    app: &App,
    work: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    let (tell, told) = oneshot::channel();
    app.later(async move { drop(tell.send(work.await)) });
    told.await.ok()
}
