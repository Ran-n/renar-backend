/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.672673
+ Revised: 	2026/12/29 18:33:54.566383
*/

//! `GET /comments`.

use std::collections::{HashMap, HashSet};

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Choice, Fields, Page, Text, Whole, json};
use renar_api_titles::NamedTitle;
use renar_model_titles::Kind;
use renar_platform_database::Work;
use renar_platform_database::social::{CommentRow, Order, ThreadKey};

use super::tree::{CommentOut, Thread};
use crate::asking::slice;

/// The replies one page loads at most, beside its first comments.
const MOST_REPLIES: usize = 1000;
const LONGEST_NAME: usize = 300;
const HALF_AN_EPISODE: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "season and episode must be given together",
);
const NO_EPISODES: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "a film or book thread has no season or episode",
);

/// Which thread, and its order.
struct Wanted {
    title: NamedTitle,
    season: Option<i32>,
    episode: Option<i32>,
    order: Order,
}

fn number(query: &mut Fields, name: &'static str, (least, most): (i64, i64)) -> Option<i32> {
    let number = query.optional(name, &Whole::between(least, most))?;
    i32::try_from(number).ok()
}

impl Wanted {
    fn read(query: &mut Fields) -> Self {
        let id = number(query, "title_id", (1, i32::MAX.into()));
        let title = NamedTitle {
            id,
            kind: query.optional("media_type", &Choice::<Kind>::of(&Kind::STORED)),
            name: query.optional("title", &Text::any().at_most(LONGEST_NAME)),
        };
        let orders = Choice::literal(&[("asc", Order::Oldest), ("desc", Order::Newest)]);
        Self {
            title,
            season: number(query, "season", (0, 1000)),
            episode: number(query, "episode", (0, 10_000)),
            order: query.or("sort", &orders, Order::Newest),
        }
    }

    /// Refuses what names no thread: the season and the episode come together, and only a series
    /// has them.
    fn check(&self, kind: Option<Kind>) -> Result<(), ApiError> {
        if self.season.is_some() != self.episode.is_some() {
            return Err(HALF_AN_EPISODE);
        }
        if kind.is_some_and(|kind| kind != Kind::Series) && self.season.is_some() {
            return Err(NO_EPISODES);
        }
        Ok(())
    }
}

/// The comments of a page: its first ones and what hangs from them.
async fn rows(
    work: &mut Work,
    reader: i32,
    roots: &[i32],
) -> Result<HashMap<i32, CommentRow>, ApiError> {
    let most = roots.len() + MOST_REPLIES;
    // One more, to tell a page that reached the cap from one that filled it.
    let mut ids = work
        .thread_ids(roots, i64::try_from(most + 1).unwrap_or(i64::MAX))
        .await?;
    if ids.len() > most {
        tracing::info!("a thread page reached the reply cap: its newest replies are not shown");
        ids.truncate(most);
    }
    let rows = work.comments(reader, &ids).await?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

/// The replies of each comment, oldest first. One by a hidden account takes what hangs from it
/// with it: a reply says nothing without what it answers.
fn replies(rows: &HashMap<i32, CommentRow>, hidden: &HashSet<i32>) -> HashMap<i32, Vec<i32>> {
    let mut all: Vec<&CommentRow> = rows.values().collect();
    all.sort_by_key(|row| (row.created_at, row.id));
    let mut replies: HashMap<i32, Vec<i32>> = HashMap::new();
    for row in all {
        let is_hidden = row.user_id.is_some_and(|user| hidden.contains(&user));
        if let Some(parent) = row.parent_id.filter(|_| !is_hidden) {
            replies.entry(parent).or_default().push(row.id);
        }
    }
    replies
}

/// The threads that start with these comments.
async fn threads(
    app: &App,
    work: &mut Work,
    (reader, key, roots): (i32, ThreadKey, &[i32]),
) -> Result<Vec<CommentOut>, ApiError> {
    let rows = rows(work, reader, roots).await?;
    let writers: Vec<i32> = rows.values().filter_map(|row| row.user_id).collect();
    let hidden = work.hidden_among(reader, &writers).await?;
    let facts = work.thread_facts((reader, key), &writers).await?;
    let thread = Thread {
        reader,
        replies: replies(&rows, &hidden),
        rows: &rows,
        writers: work.writers(&writers).await?,
        facts: facts.into_iter().map(|one| (one.user_id, one)).collect(),
        perks: app.site().perks,
    };
    Ok(roots.iter().filter_map(|id| thread.told(*id, 0)).collect())
}

/// Top-level comments of one thread, a page at a time, each with its replies beneath. The page
/// counts top-level comments only, and replies read oldest first whatever the order.
pub async fn list(call: Call) -> Answer {
    let (work, account) = call.app.signed_in(&call.asked).await?;
    drop(work);
    let mut query = call.query();
    let wanted = Wanted::read(&mut query);
    let page = Page::read(&mut query);
    query.finish()?;
    wanted.check(wanted.title.kind)?;
    let none = || Ok(page.told(json(StatusCode::OK, &Vec::<CommentOut>::new())?));
    let Some(title) = wanted.title.find(&call.app).await? else {
        return none();
    };
    wanted.check(Some(title.kind))?;
    let key = ThreadKey {
        title_id: title.id,
        episode: wanted.season.zip(wanted.episode),
    };
    let mut work = call.app.database.begin().await?;
    let order = (key, wanted.order);
    let roots = work.thread_roots(account.id, order, slice(page)).await?;
    let told = threads(&call.app, &mut work, (account.id, key, &roots)).await?;
    Ok(page.told(json(StatusCode::OK, &told)?))
}

/// One comment just written, without replies.
pub async fn written(
    app: &App,
    (reader, key): (i32, ThreadKey),
    id: i32,
) -> Result<Option<CommentOut>, ApiError> {
    let mut work = app.database.begin().await?;
    let told = threads(app, &mut work, (reader, key, &[id])).await?;
    Ok(told.into_iter().next())
}
