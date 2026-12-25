/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.538735
+ Revised: 	2026/12/25 16:38:37.752793
*/

//! ISBNs. One names one edition, so each is kept in one form: thirteen digits.

/// The letters of an ISBN as typed, with hyphens and spaces.
fn letters(typed: &str) -> String {
    let is_kept = |char: &char| !renar_model_auth::is_space(*char) && *char != '-';
    typed
        .chars()
        .filter(is_kept)
        .flat_map(char::to_uppercase)
        .collect()
}

/// Each letter's worth in an ISBN of ten, where the last may be an X.
fn worths(isbn: &str) -> Option<Vec<u32>> {
    let last = isbn.len().checked_sub(1)?;
    let worth = |(place, char): (usize, char)| match char {
        'X' if place == 9 && place == last => Some(10),
        _ => char.to_digit(10),
    };
    isbn.chars().enumerate().map(worth).collect()
}

fn is_isbn10(isbn: &str) -> bool {
    let sum = |worths: Vec<u32>| {
        (1..=10)
            .rev()
            .zip(worths)
            .map(|(a, b): (u32, u32)| a * b)
            .sum()
    };
    isbn.len() == 10
        && worths(isbn)
            .map(sum)
            .is_some_and(|sum: u32| sum.is_multiple_of(11))
}

/// The last digit of an ISBN of thirteen, from the twelve before it.
fn check_digit(first: &str) -> Option<u32> {
    let mut sum = 0;
    for (place, char) in first.chars().enumerate() {
        sum += char.to_digit(10)? * if place.is_multiple_of(2) { 1 } else { 3 };
    }
    Some((10 - sum % 10) % 10)
}

/// The ISBN of thirteen digits that a text names, whether it has ten or thirteen, with hyphens or
/// spaces or without. None when it isn't one or its last digit is wrong.
#[must_use]
pub fn normal_isbn(typed: &str) -> Option<String> {
    let isbn = letters(typed);
    if !isbn.is_ascii() {
        return None;
    }
    let first = if is_isbn10(&isbn) {
        format!("978{}", isbn.get(..9)?)
    } else {
        let is_new = isbn.len() == 13 && (isbn.starts_with("978") || isbn.starts_with("979"));
        isbn.get(..12).filter(|_| is_new)?.to_owned()
    };
    let whole = format!("{first}{}", check_digit(&first)?);
    (isbn.len() == 10 || whole == isbn).then_some(whole)
}

/// An ISBN of ten as it is stored; none when it isn't one.
#[must_use]
pub fn clean_isbn10(typed: &str) -> Option<String> {
    Some(letters(typed)).filter(|isbn| is_isbn10(isbn))
}
