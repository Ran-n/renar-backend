/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:54.663110
+ Revised: 	2026/12/25 17:09:54.663110
*/

//! A date written as Python's `date.fromisoformat` reads it: as a day of a month or of a week,
//! with or without its hyphens.

use chrono::{NaiveDate, Weekday};

fn number(digits: &str) -> Option<u32> {
    let is_digits = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| is_digits)
}

fn of_week(year: i32, rest: &str, hyphen: &str) -> Option<NaiveDate> {
    let week = number(rest.get(..2)?)?;
    let day = match rest.get(2..)? {
        "" => 1,
        day => number(day.strip_prefix(hyphen).filter(|day| day.len() == 1)?)?,
    };
    let day = Weekday::try_from(u8::try_from(day.checked_sub(1)?).ok()?).ok()?;
    NaiveDate::from_isoywd_opt(year, week, day)
}

/// The date a text names, if it is one in these forms.
#[must_use]
pub fn iso_date(text: &str) -> Option<NaiveDate> {
    let year = i32::try_from(number(text.get(..4)?)?).ok()?;
    let rest = text.get(4..)?;
    let (rest, hyphen) = match rest.strip_prefix('-') {
        Some(rest) => (rest, "-"),
        None => (rest, ""),
    };
    let date = if let Some(week) = rest.strip_prefix('W') {
        of_week(year, week, hyphen)
    } else {
        let month = number(rest.get(..2)?)?;
        let day = rest.get(2..)?.strip_prefix(hyphen)?;
        let day = number(day.get(..2).filter(|_| day.len() == 2)?)?;
        NaiveDate::from_ymd_opt(year, month, day)
    };
    // Python's years start at 1.
    date.filter(|_| year > 0)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::iso_date;

    #[test]
    fn a_date_is_read_in_every_form_python_reads() {
        let day = NaiveDate::from_ymd_opt(2021, 1, 4);
        for text in [
            "2021-01-04",
            "20210104",
            "2021-W01-1",
            "2021W011",
            "2021-W01",
            "2021W01",
        ] {
            assert_eq!(iso_date(text), day, "{text}");
        }
        for text in [
            "",
            "2021",
            "2021-1-4",
            "2021-0104",
            "202101-04",
            "2021-02-30",
            "2021-W54-1",
            "2021-W01-8",
            "2021-W011",
            "0000-01-01",
            "+021-01-04",
            "2021-01-04T00:00",
            "２０２１-01-04",
        ] {
            assert_eq!(iso_date(text), None, "{text}");
        }
    }
}
