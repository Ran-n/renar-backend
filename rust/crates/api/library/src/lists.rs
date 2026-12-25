/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.484201
+ Revised: 	2026/12/25 17:42:53.237344
*/

//! People's own lists of titles.

mod items;

use items::Item;
pub use items::{add_item, remove_item, reorder};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, Page, Text, Whole, empty, json, moment};
use renar_platform_database::library::UserList;
use renar_platform_database::{Account, Work};
use serde::Serialize;

use crate::owned::NOT_FOUND;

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
