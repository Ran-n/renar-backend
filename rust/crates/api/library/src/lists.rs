/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.484201
+ Revised: 	2026/12/25 17:09:57.484201
*/

//! People's own lists of titles.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{
    Answer, ApiError, Call, Choice, Fields, List, Page, Text, Whole, empty, json, moment,
};
use renar_api_titles::NamedTitle;
use renar_model_titles::{Kind, title_url};
use renar_platform_database::library::{ListEntry, UserList};
use renar_platform_database::{Account, Work};
use serde::Serialize;

use crate::owned::{NOT_FOUND, number};

/// The most titles one list holds.
const MOST_ITEMS: usize = 2000;
const HAS_IT: ApiError = ApiError::Refused(StatusCode::CONFLICT, "Title already in this list");
const FULL: ApiError = ApiError::Refused(StatusCode::CONFLICT, "A list holds at most 2000 titles");
const NOT_ALL: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "item_ids must contain every item in this list exactly once",
);

/// A list without what is in it.
#[derive(Serialize)]
struct Overview {
    id: i32,
    name: String,
    item_count: i64,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "moment")]
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct Item {
    id: i32,
    title_id: i32,
    media_type: &'static str,
    title: String,
    poster_url: Option<String>,
    position: i32,
}

#[derive(Serialize)]
struct Detail {
    #[serde(flatten)]
    overview: Overview,
    items: Vec<Item>,
}

impl From<UserList> for Overview {
    fn from(list: UserList) -> Self {
        Self {
            id: list.id,
            name: list.name,
            item_count: list.item_count,
            created_at: list.created_at,
            updated_at: list.updated_at,
        }
    }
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

/// A list of an account, by the number a request gave.
async fn owned_list(work: &mut Work, account: &Account, id: i64) -> Result<UserList, ApiError> {
    let list = work.user_list(id).await?;
    list.filter(|list| list.user_id == account.id)
        .ok_or(NOT_FOUND)
}

fn list_number(call: &Call) -> (Fields, i64) {
    let mut path = call.path();
    let id = path.required("list_id", &Whole::any());
    (path, id)
}

async fn detail(work: &mut Work, account: &Account, id: i64) -> Answer {
    let list = owned_list(work, account, id).await?;
    let items = work.list_contents(list.id).await?;
    let out = Detail {
        overview: list.into(),
        items: items.into_iter().map(Item::from).collect(),
    };
    json(StatusCode::OK, &out)
}

/// `GET /lists`
pub async fn all(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let page = Page::read(&mut query);
    query.finish()?;
    let lists = work
        .user_lists(account.id, (page.limit, page.offset))
        .await?;
    let out: Vec<Overview> = lists.into_iter().map(Overview::from).collect();
    Ok(page.told(json(StatusCode::OK, &out)?))
}

fn name_of(fields: &mut Fields) -> String {
    fields.required("name", &Text::trimmed().long(1, 100))
}

/// `POST /lists`
pub async fn create(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let name = name_of(&mut fields);
    fields.finish()?;
    let id = work.make_list(account.id, &name).await?;
    let list = owned_list(&mut work, &account, id.into()).await?;
    work.commit().await?;
    json(StatusCode::CREATED, &Overview::from(list))
}

/// `GET /lists/{list_id}`
pub async fn show(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id) = list_number(&call);
    path.finish()?;
    detail(&mut work, &account, id).await
}

/// `PATCH /lists/{list_id}`
pub async fn rename(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id) = list_number(&call);
    let mut fields = sent.fields();
    let name = name_of(&mut fields);
    Fields::finish_all([path, fields])?;
    let list = owned_list(&mut work, &account, id).await?;
    work.rename_list(list.id, &name).await?;
    let list = owned_list(&mut work, &account, id).await?;
    work.commit().await?;
    json(StatusCode::OK, &Overview::from(list))
}

/// `DELETE /lists/{list_id}`
pub async fn delete(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id) = list_number(&call);
    path.finish()?;
    let list = owned_list(&mut work, &account, id).await?;
    // The adds' lock: none may slip in between emptying and deleting.
    if !work.lock_list(list.id).await? {
        return Err(NOT_FOUND);
    }
    work.delete_list(list.id).await?;
    work.commit().await?;
    Ok(empty())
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
