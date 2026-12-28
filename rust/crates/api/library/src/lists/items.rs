/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:42:53.287415
+ Revised: 	2026/12/28 04:21:21.444686
*/

//! What is in a list: putting a title in, taking it out and the order.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Choice, Fields, List, Text, Whole, empty, json};
use renar_api_titles::NamedTitle;
use renar_model_titles::{Kind, title_url};
use renar_platform_database::library::ListEntry;
use serde::Serialize;

use super::{detail, list_number, owned_list};
use crate::owned::{NOT_FOUND, number};

/// The most titles one list holds.
const MOST_ITEMS: usize = 2000;
const HAS_IT: ApiError = ApiError::Refused(StatusCode::CONFLICT, "Title already in this list");
const FULL: ApiError = ApiError::Refused(StatusCode::CONFLICT, "A list holds at most 2000 titles");
const NOT_ALL: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "item_ids must contain every item in this list exactly once",
);

/// A title in a list.
#[derive(Serialize)]
pub(super) struct Item {
    id: i32,
    pub(super) title_id: i32,
    media_type: &'static str,
    pub(super) title: String,
    poster_url: Option<String>,
    position: i32,
}

impl From<ListEntry> for Item {
    fn from(entry: ListEntry) -> Self {
        let has_poster = entry.poster_url.is_some_and(|url| !url.is_empty());
        Self {
            id: entry.id,
            title_id: entry.title_id,
            media_type: entry.kind.stored(),
            title: entry.title,
            poster_url: has_poster.then(|| title_url(entry.title_id, "poster")),
            position: entry.position,
        }
    }
}

fn read_named(fields: &mut Fields) -> NamedTitle {
    let kind = fields.required("media_type", &Choice::of(&Kind::STORED));
    let id = fields.optional("title_id", &Whole::between(1, i32::MAX.into()));
    let name = Text::trimmed().nullable().long(1, 300);
    NamedTitle {
        id: id.map(number),
        kind: Some(kind),
        name: fields.optional("title", &name),
    }
}

/// `POST /lists/{list_id}/items`
pub async fn add_item(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id) = list_number(&call);
    let mut fields = sent.fields();
    let named = read_named(&mut fields);
    Fields::finish_all([path, fields])?;
    let list = owned_list(&mut work, &account, id).await?;
    if !work.lock_list(list.id).await? {
        return Err(NOT_FOUND);
    }
    let title = named.hold(&mut work).await?;
    let items = work.list_contents(list.id).await?;
    if items.iter().any(|item| item.title_id == title.id) {
        return Err(HAS_IT);
    }
    if items.len() >= MOST_ITEMS {
        return Err(FULL);
    }
    let added = work.add_to_list(list.id, title.id).await?.ok_or(HAS_IT)?;
    let items = work.list_contents(list.id).await?;
    let added = items.into_iter().find(|item| item.id == added);
    work.commit().await?;
    json(StatusCode::CREATED, &Item::from(added.ok_or(NOT_FOUND)?))
}

/// `DELETE /lists/{list_id}/items/{item_id}`
pub async fn remove_item(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (mut path, id) = list_number(&call);
    let item = path.required("item_id", &Whole::any());
    path.finish()?;
    let list = owned_list(&mut work, &account, id).await?;
    if !work.remove_from_list(list.id, item).await? {
        return Err(NOT_FOUND);
    }
    work.commit().await?;
    Ok(empty())
}

/// `PUT /lists/{list_id}/items/reorder`
pub async fn reorder(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id) = list_number(&call);
    let mut fields = sent.fields();
    let ids = List::counted(Whole::any(), (1, MOST_ITEMS));
    let ids = fields.required("item_ids", &ids);
    Fields::finish_all([path, fields])?;
    let list = owned_list(&mut work, &account, id).await?;
    let mut there: Vec<i64> = work
        .list_contents(list.id)
        .await?
        .iter()
        .map(|item| item.id.into())
        .collect();
    let mut wanted = ids.clone();
    there.sort_unstable();
    wanted.sort_unstable();
    if there != wanted {
        return Err(NOT_ALL);
    }
    let order: Vec<i32> = ids.into_iter().map(number).collect();
    work.reorder_list(list.id, &order).await?;
    let answer = detail(&mut work, &account, id).await;
    work.commit().await?;
    answer
}
