/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:31:52.897688
+ Revised: 	2026/12/25 18:31:52.897688
*/

//! What a forge's answer says, whichever of the two shapes it has.

use serde_json::{Map, Value};

use crate::Release;

/// An address that is safe to show as a link and to download from. A forge that was broken into
/// could name a script or an address without encryption.
fn safe(address: Option<&Value>) -> Option<&str> {
    let address = address?.as_str()?;
    let host = address.strip_prefix("https://")?;
    (!host.is_empty() && !host.starts_with(['/', '?', '#'])).then_some(address)
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The files of a list that have a name and a safe address.
fn files(
    list: Option<&Value>,
    address: impl Fn(&Map<String, Value>) -> Option<&Value>,
) -> Vec<(String, String)> {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    let file = |one: &Map<String, Value>| {
        let name = one.get("name")?.as_str().filter(|name| !name.is_empty())?;
        Some((name.to_owned(), safe(address(one))?.to_owned()))
    };
    list.filter_map(Value::as_object).filter_map(file).collect()
}

/// `GitLab` gives a file two addresses: one that stays the same, which it may leave out.
fn steady(link: &Map<String, Value>) -> Option<&Value> {
    let direct = link.get("direct_asset_url");
    let direct = direct.filter(|url| url.as_str().is_some_and(|url| !url.is_empty()));
    direct.or_else(|| link.get("url"))
}

/// The release of an answer; none when it names no tag.
pub fn release(told: &Value, forge: &str) -> Option<Release> {
    let tag = told.get("tag_name")?.as_str()?.trim().to_owned();
    let forge = forge.to_owned();
    let assets = told.get("assets");
    if let Some(Value::Object(assets)) = assets {
        let page = told.get("_links").and_then(|links| links.get("self"));
        return Some(Release {
            tag,
            forge,
            page_url: safe(page).unwrap_or_default().to_owned(),
            notes: text(told.get("description")),
            files: files(assets.get("links"), steady),
        });
    }
    Some(Release {
        tag,
        forge,
        page_url: safe(told.get("html_url")).unwrap_or_default().to_owned(),
        notes: text(told.get("body")),
        files: files(assets, |asset| asset.get("browser_download_url")),
    })
}
