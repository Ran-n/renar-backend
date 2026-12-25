/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.402736
+ Revised: 	2026/12/25 18:37:36.402736
*/

//! What an account reads about the new legal texts, in its language.

use std::sync::LazyLock;

use askama::Template;
use chrono::{Datelike, NaiveDate};
use serde_json::Value;

const TERMS: &str = "https://renar.app/terms/";
const PRIVACY: &str = "https://renar.app/privacy/";

/// The languages it is written in, in the page's order. Any other gets English.
pub const LANGUAGES: [&str; 5] = ["en", "gl", "pt", "es", "eo"];

static WORDING: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/legal_notice.json")).unwrap_or_default()
});

/// The notice for one account.
pub struct Message {
    pub subject: String,
    /// The notification in the app: its title and what it says.
    pub title: String,
    pub body: String,
    /// The e-mail, plain and as HTML.
    pub text: String,
    pub html: String,
}

#[derive(Template)]
#[template(path = "mail/legal.html")]
struct Page<'a> {
    parts: &'a [String],
}

struct Words(&'static Value);

impl Words {
    fn of(language: &str) -> Self {
        let own = language
            .split('-')
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let known = WORDING.get(own).or_else(|| WORDING.get("en"));
        Self(known.unwrap_or(&Value::Null))
    }

    fn say(&self, key: &str) -> String {
        let said = self.0.get(key).and_then(Value::as_str);
        said.unwrap_or_default().to_owned()
    }

    fn date(&self, day: NaiveDate) -> String {
        let month = usize::try_from(day.month0()).unwrap_or_default();
        let months = self.0.get("months");
        let month = months.and_then(|names| names.get(month));
        self.say("date")
            .replace("{day}", &day.day().to_string())
            .replace("{month}", month.and_then(Value::as_str).unwrap_or_default())
            .replace("{year}", &day.year().to_string())
    }
}

impl Message {
    pub fn new(language: &str, username: &str, applies_on: NaiveDate) -> Self {
        let words = Words::of(language);
        let applies = words.say("applies");
        let applies = applies.replace("{date}", &words.date(applies_on));
        let links = words.say("links").replace("{terms}", TERMS);
        let links = links.replace("{privacy}", PRIVACY);
        let disagree = words.say("disagree");
        let body = format!("{applies} {disagree}\n{links}");
        let parts = [
            words.say("hello").replace("{username}", username),
            words.say("what"),
            applies,
            disagree,
            links,
            words.say("signature"),
        ];
        Self {
            subject: words.say("subject"),
            title: words.say("title"),
            body,
            // A template of texts alone can't fail to be written.
            html: Page { parts: &parts }.render().unwrap_or_default(),
            text: parts.join("\n\n"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(language: &str) -> Message {
        let day = NaiveDate::from_ymd_opt(2026, 12, 24).expect("a day");
        Message::new(language, "<b>", day)
    }

    #[test]
    fn it_is_whole_in_every_language() {
        for language in LANGUAGES {
            let message = message(language);
            let all = [
                &message.subject,
                &message.title,
                &message.body,
                &message.text,
            ];
            for text in all {
                assert!(
                    !text.is_empty() && !text.contains('{'),
                    "{language}: {text}"
                );
            }
            assert!(message.body.contains(TERMS) && message.body.contains(PRIVACY));
            assert!(message.html.contains("&lt;b&gt;") && !message.html.contains("<b>"));
        }
    }

    #[test]
    fn the_day_is_written_as_each_language_does() {
        assert!(message("en").text.contains("from 24 December 2026."));
        assert!(
            message("gl-ES")
                .text
                .contains("desde o 24 de decembro de 2026.")
        );
        assert_eq!(message("de").subject, message("en").subject);
    }
}
