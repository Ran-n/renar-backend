/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.726739
+ Revised: 	2026/12/25 19:45:13.259641
*/

//! The lists of an export. What is in one is written in a single cell, the way the Go language
//! prints a list of maps: `[map[created_at:1.6e+09 id:81189 type:series] map[…]]`.

use renar_model_auth::{is_space, strip};
use renar_outside_tvdb::series_id;

use super::super::tables::{Cells, Table, Tables};
use super::films::Films;
use super::moment;
use crate::refusal::Refusal;
use crate::values::{list_name, plain};

const LISTS: Table = Table {
    name: "lists-prod-lists.csv",
    columns: &["type", "name", "s_key", "created_at", "objects"],
    is_keyed: false,
};

/// Something in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A series, by its number at `TheTVDB`.
    Series(i32),
    /// A film, by its name and the year it came out.
    Film(String, Option<String>),
    /// Nothing that the export says enough of.
    Unknown,
}

/// A list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    pub name: String,
    pub items: Vec<Item>,
}

/// The value of a key in what one map holds: the last one, if it is there twice.
fn value<'a>(map: &'a str, key: &str) -> &'a str {
    let pairs = map.split(is_space).rev();
    let mut pairs = pairs.filter_map(|pair| pair.split_once(':'));
    let found = pairs.find(|(name, _)| *name == key);
    found.map_or("", |(_, value)| value)
}

fn item(map: &str, films: &Films) -> Item {
    match value(map, "type") {
        "series" => series_id(value(map, "id")).map_or(Item::Unknown, Item::Series),
        "movie" => films
            .of_id(value(map, "uuid"))
            .map_or(Item::Unknown, |(name, year)| {
                Item::Film(name.clone(), year.clone())
            }),
        _ => Item::Unknown,
    }
}

/// What is in a list. A map without a single pair is nothing at all.
fn items(cell: &str, films: &Films) -> Vec<Item> {
    let cell = strip(cell);
    if !cell.starts_with('[') || !cell.ends_with(']') {
        return Vec::new();
    }
    let maps = cell.split("map[").skip(1);
    let maps = maps.filter_map(|map| Some(map.split_once(']')?.0));
    let maps = maps.filter(|map| map.split(is_space).any(|pair| pair.contains(':')));
    maps.map(|map| item(map, films)).collect()
}

/// A list's name. The two that TV Time makes by itself have none, and others may lack one: those
/// go by the day they were made, for their owner to rename.
fn name(cells: &Cells<'_>) -> String {
    let own = list_name(&cells.text(1));
    if !own.is_empty() {
        return own;
    }
    match strip(&cells.text(2)) {
        "favorite-movies" => return "Favorite Movies".to_owned(),
        "favorite-series" => return "Favorite Shows".to_owned(),
        _ => {}
    }
    let made = cells.text(3);
    let made = strip(&made);
    let day = moment(Some(made)).map_or_else(
        || {
            let day: String = made.chars().take(10).collect();
            plain(&day)
        },
        |made| made.format("%Y-%m-%d").to_string(),
    );
    let is_told = made.chars().count() >= 10 && !day.is_empty();
    let day = if is_told { day.as_str() } else { "unknown" };
    format!("Imported list ({day})")
}

/// Reads the lists. One row isn't one: it sums them up.
pub fn read(tables: &mut Tables<'_>, films: &Films) -> Result<Vec<Option<List>>, Refusal> {
    let mut lists = Vec::new();
    tables.each(&LISTS, |cells| {
        let is_list = strip(&cells.text(0)) == "list";
        lists.push(is_list.then(|| List {
            name: name(cells),
            items: items(&cells.text(4), films),
        }));
    })?;
    Ok(lists)
}

#[cfg(test)]
mod tests {
    use super::{Films, Item, items};

    #[test]
    fn a_list_is_read_as_go_prints_it() {
        let read = |cell: &str| items(cell, &Films::default());
        let two = "[map[created_at:1.6e+09 id:81189 type:series] map[type:movie uuid:a-b]]";
        assert_eq!(read(two), [Item::Series(81189), Item::Unknown]);
        assert_eq!(read(" [map[id:7\ttype:series]] "), [Item::Series(7)]);
        assert_eq!(read("[map[id:7 id:8 type:series]]"), [Item::Series(8)]);
        assert_eq!(read("[map[type:series id:7/../8]]"), [Item::Unknown]);
        for nothing in [
            "",
            "[]",
            "map[id:7 type:series]",
            "[map[] map[ ] map[id]]",
            "[map[id:7",
        ] {
            assert_eq!(read(nothing), [], "{nothing}");
        }
    }
}
