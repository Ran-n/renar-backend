/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:17.545380
+ Revised: 	2026/12/29 19:45:26.370245
*/

//! Work on what very many people have: in steps that give way to requests.

use std::time::{Duration, Instant};

use renar_platform_database::Failure;

use crate::{ApiError, App};

/// How often what is owed to many accounts is looked for.
const SHARED_EVERY: Duration = Duration::from_secs(5);
/// How often everybody's watch time is counted anew, at most.
const ROUND_EVERY: Duration = Duration::from_hours(24);
/// How long work that gave way to a request waits before it tries again.
const PAUSES: [Duration; 4] = [
    Duration::from_millis(50),
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// Whether something failed only because others worked on the same rows.
pub trait GaveWay {
    /// Whether it may simply be tried again.
    fn gave_way(&self) -> bool;
}

impl GaveWay for Failure {
    fn gave_way(&self) -> bool {
        Self::gave_way(self)
    }
}

impl GaveWay for ApiError {
    fn gave_way(&self) -> bool {
        matches!(self, Self::Database(failure) if failure.gave_way())
    }
}

/// Does something in a transaction of its own that gives way to requests
/// (`Database::begin_giving_way`), and again a few times when it did.
///
/// # Errors
///
/// Those of the work; when it gave way each time, the last.
pub async fn patiently<T, E: GaveWay, F: Future<Output = Result<T, E>>>(
    work: impl Fn() -> F,
) -> Result<T, E> {
    for pause in PAUSES {
        match work().await {
            Err(error) if error.gave_way() => tokio::time::sleep(pause).await,
            done => return done,
        }
    }
    work().await
}

/// Takes the entries of a title over to the one it is about to be joined to, until few enough are left
/// to go with it.
///
/// # Errors
///
/// When the database fails. What was taken over stays there.
pub async fn join_ahead(app: &App, (gone, kept): (i32, i32)) -> Result<(), Failure> {
    while let Some(pictures) = patiently(|| app.database.join_step(gone, kept)).await? {
        app.drop_pictures(pictures).await;
    }
    Ok(())
}

/// Says that a part of the work failed. It is still written down, and tried again.
fn told(app: &App, what: &str, done: Result<(), Failure>) {
    if let Err(failure) = done {
        app.database.heal(&failure);
        tracing::error!("{what} now: {failure}");
    }
}

/// Goes on with the entries of every title whose series ended or goes on. One that fails keeps no
/// other waiting.
async fn settle_titles(app: &App) -> Result<(), Failure> {
    let mut after = 0;
    while let Some(title) = app.database.next_unsettled(after).await? {
        after = title;
        let settled = async {
            while patiently(|| app.database.settle_step(title)).await? {}
            Ok(())
        };
        let what = format!("the entries of title {title} can't be looked at");
        told(app, &what, settled.await);
    }
    Ok(())
}

/// The same for the entries of whoever chose to see leaks, or not to any more.
async fn settle_accounts(app: &App) -> Result<(), Failure> {
    let mut after = 0;
    while let Some(user) = app.database.next_undecided(after).await? {
        after = user;
        let settled = patiently(|| app.database.settle_account(user)).await;
        let what = format!("the entries of account id={user} can't be looked at");
        told(app, &what, settled);
    }
    Ok(())
}

async fn hand_out(app: &App) -> Result<(), Failure> {
    while patiently(|| app.database.hand_out_minutes()).await? > 0 {}
    Ok(())
}

async fn recount_racers(app: &App) -> Result<(), Failure> {
    while app.database.find_racers().await? {}
    let mut after = 0;
    while let Some(user) = app.database.next_to_recount(after).await? {
        after = user;
        let counted = patiently(|| app.database.recount_noted(user)).await;
        let what = format!("the watch time of account id={user} can't be counted anew");
        told(app, &what, counted);
    }
    Ok(())
}

/// Goes on with what a change of a title means for everyone who has it. Each part is done whatever
/// becomes of the others.
pub async fn share_out(app: &App) {
    let settled = settle_titles(app).await;
    told(app, "nobody's status can be looked at", settled);
    let settled = settle_accounts(app).await;
    told(app, "nobody's choice about leaks can be looked at", settled);
    let handed_out = hand_out(app).await;
    told(app, "what people are owed can't be handed out", handed_out);
    let recounted = recount_racers(app).await;
    told(app, "watch time can't be counted anew", recounted);
}

/// Counts the watch time of a few accounts anew, those after one, and says after which to go on: none once
/// all were counted. One that can't be counted is logged and passed.
///
/// # Errors
///
/// When the database doesn't answer at all. It goes on with the same account then.
pub async fn recount_some(app: &App, after: &mut Option<i32>) -> Result<(), Failure> {
    let Some(from) = *after else {
        return Ok(());
    };
    let users = app.database.accounts_after(from).await?;
    if users.is_empty() {
        *after = None;
    }
    for user in users {
        let counted = patiently(|| app.database.recount_account(user)).await;
        if counted.is_err() && !app.database.answers().await {
            return counted;
        }
        let what = format!("the watch time of account id={user} can't be counted anew");
        told(app, &what, counted);
        *after = Some(user);
    }
    Ok(())
}

/// Counting everybody's watch time anew, a few accounts at a time, at most once a day each.
struct Round {
    begun: Instant,
    /// The account to go on after; none once all were counted.
    after: Option<i32>,
}

impl Round {
    async fn begin(app: &App) -> Self {
        let any = app.database.any_account().await;
        Self {
            begun: Instant::now(),
            after: Some(any.unwrap_or_default()),
        }
    }

    async fn step(&mut self, app: &App) -> Result<(), Failure> {
        if self.after.is_none() && self.begun.elapsed() >= ROUND_EVERY {
            self.begun = Instant::now();
            self.after = Some(0);
        }
        recount_some(app, &mut self.after).await
    }
}

/// The same for ever, and beside it whoever's watch time is wrong all the same is put right.
pub async fn keep_shared_out(app: App) {
    let mut round = Round::begin(&app).await;
    loop {
        share_out(&app).await;
        let counted = round.step(&app).await;
        told(&app, "watch time can't be looked over", counted);
        tokio::time::sleep(SHARED_EVERY).await;
    }
}
