/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.891178
+ Revised: 	2026/12/25 19:45:13.409706
*/

//! The names in an export, and how they may differ from those of a catalogue.

use std::sync::LazyLock;

use regex::Regex;
use renar_model_auth::{casefold, strip};

use super::likeness::likeness;

/// What is put round or after an episode's name to number its parts: `(1)`, `前編`.
static DECORATION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[(（][^)）]*[)）]|[前後]編\s*$").ok());

/// An episode's name as short as this is inside many others ("Pilot", "Part 2"), so it only
/// counts when the two are the same.
const LONG_ENOUGH: usize = 8;

/// A name without the year TV Time puts after it to tell a remake from its original, `Shogun
/// 1980`, and that year. The catalogue finds nothing by a name with a year in it.
pub fn split_year(name: &str) -> Option<(&str, &str)> {
    let name = strip(name);
    let name = name.strip_suffix(')').unwrap_or(name);
    let (base, year) = name.split_at_checked(name.len().checked_sub(4)?)?;
    let is_year = matches!(year.as_bytes(), [b'1', b'9', rest @ ..] | [b'2', b'0', rest @ ..]
        if rest.iter().all(u8::is_ascii_digit));
    let base = strip(base);
    (is_year && base.chars().nth(1).is_some() && !base.contains('\n')).then_some((base, year))
}

fn is_unspaced(letter: char) -> bool {
    matches!(letter, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}')
}

/// A Japanese or Chinese name without its spaces: those languages have none, and one that got in
/// keeps the catalogue from finding it.
pub fn without_spaces(name: &str) -> Option<String> {
    (name.contains(' ') && name.contains(is_unspaced)).then(|| name.replace(' ', ""))
}

/// How alike two names are, whatever their case.
pub fn alike(left: &str, right: &str) -> f64 {
    let form = |name: &str| casefold(strip(name));
    likeness(&form(left), &form(right))
}

/// The ways to read a name as a series and one of its episodes, the surest first: `進撃の巨人 -
/// Wall Sina, Goodbye`, `Thus Spoke Kishibe Rohan 2: Mutsu-kabe Hill`. TV Time has specials as
/// titles of their own, which no catalogue does. A wrong one leads to no episode.
pub fn series_and_episode(name: &str) -> Vec<(String, String)> {
    let mut read = Vec::new();
    if let Some((series, episode)) = name.split_once(" - ") {
        read.push((strip(series), strip(episode)));
    }
    if let Some((series, episode)) = name.rsplit_once(": ") {
        let (series, episode) = (strip(series), strip(episode));
        read.push((series, episode));
        read.extend(without_number(series).map(|series| (series, episode)));
    }
    let is_whole = |(series, episode): &(&str, &str)| !series.is_empty() && !episode.is_empty();
    let read = read.into_iter().filter(is_whole);
    read.map(|(series, episode)| (series.to_owned(), episode.to_owned()))
        .collect()
}

/// A name without the number at its end, `Kishibe Rohan 2`.
fn without_number(name: &str) -> Option<&str> {
    let base = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let is_short = matches!(name.len() - base.len(), 1 | 2);
    let trimmed = base.trim_end();
    (is_short && trimmed.len() < base.len()).then_some(trimmed)
}

/// An episode's name without what numbers its parts.
fn core(name: &str) -> String {
    let bare = DECORATION
        .as_ref()
        .map_or_else(|| name.into(), |marks| marks.replace_all(name, ""));
    casefold(strip(&bare))
}

/// How likely two names are of one episode. That one is inside the other says more than their
/// letters do: `Lost Girls: Wall Sina, Goodbye (1)` is `Wall Sina, Goodbye 前編`.
pub fn episode_likeness(left: &str, right: &str) -> f64 {
    let (left, right) = (casefold(strip(left)), casefold(strip(right)));
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    if left == right {
        return 1.0;
    }
    let (left_core, right_core) = (core(&left), core(&right));
    let is_inside =
        |core: &str, text: &str| core.chars().count() >= LONG_ENOUGH && text.contains(core);
    if !left_core.is_empty() && left_core == right_core {
        0.95
    } else if is_inside(&left_core, &right) || is_inside(&right_core, &left) {
        0.9
    } else {
        likeness(&left, &right)
    }
}

#[cfg(test)]
mod tests {
    use super::{episode_likeness, series_and_episode, split_year, without_spaces};

    #[test]
    fn a_year_is_split_off_as_python_does_it() {
        for (name, split) in [
            ("Shogun", None),
            ("Shogun 1980", Some(("Shogun", "1980"))),
            // The bracket stays; the catalogue doesn't mind.
            ("Shogun (1980)", Some(("Shogun (", "1980"))),
            (" Shogun 1980 ", Some(("Shogun", "1980"))),
            ("Ab1980", Some(("Ab", "1980"))),
            ("Foo 11980", Some(("Foo 1", "1980"))),
            ("Blade Runner 2049", Some(("Blade Runner", "2049"))),
            ("Room 1899", None),
            ("1980", None),
            ("A 1980", None),
            ("龍 ２０２０", None),
            ("", None),
        ] {
            assert_eq!(split_year(name), split, "{name:?}");
        }
    }

    #[test]
    fn only_a_name_in_a_script_without_spaces_loses_them() {
        assert_eq!(without_spaces("Blade Runner"), None);
        assert_eq!(without_spaces("ドラゴンボール"), None);
        let spaced = without_spaces("ドラゴンボール超スーパー ヒーロー");
        assert_eq!(spaced.as_deref(), Some("ドラゴンボール超スーパーヒーロー"));
    }

    #[test]
    fn a_special_is_read_as_a_series_and_an_episode() {
        let read = |name: &str| {
            let read = series_and_episode(name).into_iter();
            read.map(|(series, episode)| format!("{series}|{episode}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(read("Dark"), [""; 0]);
        assert_eq!(read("Dark - "), [""; 0]);
        assert_eq!(read("進撃の巨人 - Wall Sina"), ["進撃の巨人|Wall Sina"]);
        let rohan = ["Rohan 2|Mutsu-kabe Hill", "Rohan|Mutsu-kabe Hill"];
        assert_eq!(read("Rohan 2: Mutsu-kabe Hill"), rohan);
        assert_eq!(read("Room 123: A"), ["Room 123|A"]);
        assert_eq!(read("A - B: C"), ["A|B: C", "A - B|C"]);
        assert_eq!(read("A: B: C"), ["A: B|C"]);
    }

    #[test]
    fn an_episode_is_told_by_its_name_whatever_numbers_its_parts() {
        for (left, right, expected) in [
            ("Finale", " finale ", 1.0),
            ("Finale (2)", "Finale", 0.95),
            ("Wall Sina, Goodbye 前編", "Wall Sina, Goodbye（1）", 0.95),
            (
                "Wall Sina, Goodbye 前編",
                "Lost Girls: Wall Sina, Goodbye (1)",
                0.9,
            ),
            ("", "Finale", 0.0),
            ("Finale", "  ", 0.0),
        ] {
            let found = episode_likeness(left, right);
            assert!((found - expected).abs() < 1e-12, "{left} {right}: {found}");
        }
        let short = episode_likeness("Pilot", "The Pilot's Wife");
        assert!(short < 0.75, "a short name is inside many: {short}");
    }
}
