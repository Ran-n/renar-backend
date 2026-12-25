/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.823222
+ Revised: 	2026/12/25 18:17:10.823222
*/

//! What the letters about a decision say, in the reader's language.

use std::sync::LazyLock;

use askama::Template;
use renar_api_shared::ApiError;
use renar_platform_database::panel::{Action, Decision};
use serde_json::Value;

static WORDING: LazyLock<Value> = LazyLock::new(|| {
    let wording = include_str!("../../data/decision_letters.json");
    serde_json::from_str(wording).unwrap_or_default()
});

struct Part {
    text: String,
    is_quote: bool,
}

#[derive(Template)]
#[template(path = "mail/decision.html")]
struct Page<'a> {
    parts: &'a [Part],
}

/// A letter without its addresses.
pub struct Written {
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// The wording of one language, English where it has none.
struct Words(&'static Value);

impl Words {
    fn of(language: &str) -> Self {
        let known = WORDING.get(language).or_else(|| WORDING.get("en"));
        Self(known.unwrap_or(&Value::Null))
    }

    fn say(&self, key: &str) -> String {
        let said = self.0.get(key).and_then(Value::as_str);
        said.unwrap_or_default().to_owned()
    }

    fn part(&self, key: &str) -> Part {
        said(self.say(key))
    }

    fn why(&self, decision: &Decision) -> Vec<Part> {
        let reason = self.say(&format!("reason.{}", decision.reason.name()));
        let mut parts = vec![self.part("reason_label"), quoted(reason)];
        if let Some(note) = &decision.note {
            parts.extend([self.part("note_label"), quoted(note.clone())]);
        }
        parts
    }
}

const fn said(text: String) -> Part {
    Part {
        text,
        is_quote: false,
    }
}

const fn quoted(text: String) -> Part {
    Part {
        text,
        is_quote: true,
    }
}

fn written(subject: String, parts: &[Part]) -> Result<Written, ApiError> {
    let html = Page { parts }.render();
    let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
    Ok(Written {
        subject,
        text: texts.join("\n\n"),
        html: html.map_err(|error| ApiError::Crash(format!("no letter: {error}")))?,
    })
}

/// To whom a decision falls on: what was done, to which content, why, whether someone reported
/// it, that no machine took part, and how to contest it.
pub fn to_owner(decision: &Decision, language: &str) -> Result<Written, ApiError> {
    let words = Words::of(language);
    let done = words.say(&format!("action.{}", decision.action.name()));
    let new_name = decision.new_username.as_deref().unwrap_or_default();
    let mut parts = vec![
        said(words.say("hello").replace("{username}", &decision.username)),
        said(done.replace("{new_username}", new_name)),
    ];
    if let Some(excerpt) = &decision.content_excerpt {
        parts.extend([words.part("content_label"), quoted(excerpt.clone())]);
    }
    parts.extend(words.why(decision));
    let origin = if decision.from_report {
        "from_report_yes"
    } else {
        "from_report_no"
    };
    parts.extend([origin, "automated", "contest", "signature"].map(|key| words.part(key)));
    written(words.say("subject_user"), &parts)
}

/// What was reported and what became of it; nothing for what nobody can report.
const fn told(action: Action) -> Option<(&'static str, &'static str)> {
    Some(match action {
        Action::CommentRemoved => ("comment", "removed"),
        Action::ReviewRemoved => ("review", "removed"),
        Action::AccountSuspended | Action::AccountClosed => ("profile", "restricted"),
        Action::CommentReportDismissed => ("comment", "none"),
        Action::ReviewReportDismissed => ("review", "none"),
        Action::ProfileReportDismissed => ("profile", "none"),
        Action::UsernameReset | Action::ReviewRightsWithdrawn => return None,
    })
}

/// To someone who reported: what became of it.
pub fn to_reporter(
    decision: &Decision,
    (name, language): (&str, &str),
) -> Result<Written, ApiError> {
    let words = Words::of(language);
    let nothing = || ApiError::Crash("nobody reports what this decision is about".to_owned());
    let (what, outcome) = told(decision.action).ok_or_else(nothing)?;
    let intro = words.say(&format!("report.{what}"));
    let mut parts = vec![
        said(words.say("hello").replace("{username}", name)),
        said(intro.replace("{author}", &decision.username)),
        words.part(&format!("outcome.{outcome}")),
    ];
    parts.extend(words.why(decision));
    parts.extend(["automated", "contest_reporter", "signature"].map(|key| words.part(key)));
    written(words.say("subject_reporter"), &parts)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use renar_platform_database::panel::{Outcome, Reason};

    use super::*;

    fn decision(action: Action) -> Decision {
        Decision {
            id: 1,
            action,
            reason: Reason::Spam,
            note: Some("<b>ads</b>".to_owned()),
            moderator: "someone".to_owned(),
            user_id: Some(2),
            username: "old {new_username}".to_owned(),
            new_username: Some("new".to_owned()),
            content_excerpt: None,
            from_report: false,
            created_at: Utc::now(),
            measure_ended_at: None,
            email_status: Outcome::Pending,
            reporters_notified: 0,
            reporters: 0,
            reporters_due: 0,
        }
    }

    #[test]
    fn every_language_says_everything() {
        let languages = WORDING.as_object().expect("languages");
        let keys = |language: &str| -> Vec<&String> {
            languages[language]
                .as_object()
                .expect("texts")
                .keys()
                .collect()
        };
        assert_eq!(languages.len(), 5);
        for language in languages.keys() {
            assert_eq!(keys(language), keys("en"), "{language}");
        }
        let words = Words::of("en");
        for action in Action::ALL {
            let action = format!("action.{}", action.name());
            assert_eq!(
                words.say(&action).is_empty(),
                action.ends_with("dismissed"),
                "{action}"
            );
        }
        for reason in Reason::ALL {
            assert!(!words.say(&format!("reason.{}", reason.name())).is_empty());
        }
    }

    #[test]
    fn a_letter_quotes_the_facts_and_escapes_them_in_its_page() {
        let letter = to_owner(&decision(Action::UsernameReset), "xx").expect("a letter");
        assert_eq!(
            letter.subject,
            "Renar: a moderation decision about your account"
        );
        assert!(
            letter
                .text
                .starts_with("Hello old {new_username},\n\nWe changed your username.")
        );
        assert!(letter.text.contains("Your new username is new."));
        assert!(letter.text.contains("<b>ads</b>"));
        assert!(letter.html.contains("&lt;b&gt;ads&lt;/b&gt;") && !letter.html.contains("<b>ads"));
    }

    #[test]
    fn who_reported_is_told_what_became_of_it() {
        for action in Action::ALL.iter().copied() {
            let letter = to_reporter(&decision(action), ("ana", "gl"));
            assert_eq!(letter.is_ok(), action.is_told_to_reporters(), "{action:?}");
        }
    }
}
