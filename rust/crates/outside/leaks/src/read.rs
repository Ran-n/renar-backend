/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:21:41.942857
+ Revised: 	2026/12/29 17:16:36.550662
*/

//! Reading the answers. What isn't of the right kind counts as missing, and what isn't surely of the
//! episodes asked for is passed over.

use chrono::DateTime;
use renar_model_library::{Sign, Witness};
use renar_model_titles::fields::{items, object, objects};
use serde_json::{Map, Value};

use crate::madrid;

type Record = Map<String, Value>;

/// Whom `OpenSubtitles` gives for all that was brought from its old site without an account ("os-auto").
const NO_ACCOUNT: i64 = 3282;

/// One answer.
pub struct Page {
    /// The signs in it, each with the number of its episode.
    pub signs: Vec<(i32, Sign)>,
    /// Whether there is nothing more of what was asked for.
    pub is_all: bool,
}

/// The digits of a number at `IMDb`, without the zeros it begins with.
pub fn imdb_number(id: &str) -> Option<&str> {
    let digits = id.strip_prefix("tt")?.trim_start_matches('0');
    let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then_some(digits)
}

/// A name as the names of releases have it: only letters and digits, with a space between words.
pub fn plain(name: &str) -> String {
    let name = name.replace(['\'', '\u{2019}'], "");
    let words = name.split(|sign: char| !sign.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// A number, also one written as a text.
fn number(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn part(value: Option<&Value>) -> Option<i32> {
    i32::try_from(number(value)?).ok()
}

fn upload(record: &Record, (season, episode): (i32, Option<i32>)) -> Option<(i32, Sign)> {
    let about = object(record.get("attributes"));
    let at = madrid::read(about.get("upload_date")?.as_str()?)?;
    let of = object(about.get("feature_details"));
    let number_in = part(of.get("episode_number"));
    let is_of_season = part(of.get("season_number")).is_none_or(|given| given == season);
    let is_asked = episode.is_none() || number_in.is_none() || number_in == episode;
    let number_in = number_in.or(episode).filter(|_| is_of_season && is_asked)?;
    let by = number(object(about.get("uploader")).get("uploader_id"));
    let by = by.filter(|by| *by != NO_ACCOUNT);
    let by = by.map_or(Witness::Anonymous, Witness::Uploader);
    Some((number_in, Sign { by, at }))
}

/// The uploads of subtitles in an answer about a season, or one episode of it.
pub fn uploads(answer: &Value, asked: (i32, Option<i32>)) -> Page {
    let signs = objects(answer.get("data")).filter_map(|one| upload(one, asked));
    Page {
        signs: signs.collect(),
        is_all: number(answer.get("total_pages")).is_none_or(|pages| pages <= 1),
    }
}

/// `moment` is the field with its time, in seconds since 1970.
fn release(record: &Record, moment: &str, (imdb_id, season): (&str, i32)) -> Option<(i32, Sign)> {
    let uris = object(record.get("ext_info")).get("uris");
    let is_it =
        |uri: &Value| uri.as_str().and_then(|uri| uri.strip_prefix("imdb:")) == Some(imdb_id);
    let is_of_series = items(uris).iter().any(is_it);
    let is_of_season = part(record.get("tv_season")) == Some(season);
    let episode = part(record.get("tv_episode")).filter(|_| is_of_series && is_of_season)?;
    let at = DateTime::from_timestamp(number(record.get(moment))?, 0)?;
    let by = Witness::Releases;
    Some((episode, Sign { by, at }))
}

/// The releases of a season in an answer that has at most so many of each kind.
pub fn releases(answer: &Value, of: (&str, i32), most: usize) -> Page {
    let (mut signs, mut is_all) = (Vec::new(), true);
    for (list, moment) in [("results", "time"), ("p2p_results", "pub_time")] {
        let list = answer.get(list);
        is_all &= items(list).len() < most;
        signs.extend(objects(list).filter_map(|one| release(one, moment, of)));
    }
    Page { signs, is_all }
}

#[cfg(test)]
mod tests {
    use super::{imdb_number, plain};

    #[test]
    fn a_name_is_looked_for_without_its_signs() {
        assert_eq!(plain("Larkhollow: Year One"), "Larkhollow Year One");
        assert_eq!(plain("Ana's  (2019)"), "Anas 2019");
    }

    #[test]
    fn a_number_there_is_its_digits() {
        assert_eq!(imdb_number("tt0012345"), Some("12345"));
        for odd in ["", "tt", "tt000", "12345", "tt12x"] {
            assert_eq!(imdb_number(odd), None, "{odd}");
        }
    }
}
