/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.690289
+ Revised: 	2026/12/25 18:17:10.690289
*/

//! Writing decisions down, in the transaction that does what they say. Their letters go out only
//! once it holds.

use renar_api_shared::App;
use renar_model_auth::strip;
use renar_platform_database::panel::{Action, NewDecision, Person, Reason};
use renar_platform_database::{Failure, Work};

use super::sending::{Claims, send_all};

/// How much of a removed text is kept and quoted.
const EXCERPT: usize = 300;

/// What is done to someone, and why.
pub struct Measure<'a> {
    pub action: Action,
    pub reason: Reason,
    /// Whom it falls on.
    pub person: &'a Person,
    /// The facts, in the moderator's words.
    pub details: &'a str,
    /// The comment or review it is about, and what it said.
    pub target_id: Option<i32>,
    pub content: Option<&'a str>,
    /// Who reported it.
    pub reporters: &'a [Person],
    /// The old name and the new one, when that is what is done.
    pub renamed: Option<(&'a str, &'a str)>,
}

impl<'a> Measure<'a> {
    /// One with nothing more to say.
    pub const fn on(person: &'a Person, (action, reason): (Action, Reason)) -> Self {
        Self {
            action,
            reason,
            person,
            details: "",
            target_id: None,
            content: None,
            reporters: &[],
            renamed: None,
        }
    }
}

/// A decision whose letters are to be sent.
pub struct Due {
    pub decision_id: i32,
    /// Whom it falls on, if they are to be told. Their address was read while they were there.
    pub owner: Option<Person>,
}

fn excerpt(content: &str) -> Option<String> {
    if content.is_empty() {
        return None;
    }
    if content.chars().count() <= EXCERPT {
        return Some(content.to_owned());
    }
    let beginning = content.chars().take(EXCERPT - 1);
    Some(beginning.chain(['…']).collect())
}

/// Writes a decision down. Do it before what it is about is gone.
pub async fn record(
    work: &mut Work,
    moderator: &str,
    measure: &Measure<'_>,
) -> Result<Due, Failure> {
    let note = strip(measure.details);
    let excerpt = measure.content.and_then(excerpt);
    let new = NewDecision {
        action: measure.action,
        reason: measure.reason,
        note: (!note.is_empty()).then_some(note),
        moderator,
        user_id: measure.person.id,
        username: measure
            .renamed
            .map_or(&measure.person.username, |(old, _)| old),
        new_username: measure.renamed.map(|(_, new)| new),
        target_id: measure.target_id,
        excerpt: excerpt.as_deref(),
    };
    let reporters: Vec<i32> = measure.reporters.iter().map(|person| person.id).collect();
    let told = !measure.action.is_dismissal();
    Ok(Due {
        decision_id: work.add_decision(&new, &reporters).await?,
        owner: told.then(|| measure.person.clone()),
    })
}

/// Keeps what was done and its decisions together, and has the letters sent afterwards.
pub async fn close(app: &App, work: Work, due: Vec<Due>) -> Result<(), Failure> {
    work.commit().await?;
    let claims = app.memory::<Claims>();
    let is_ours = |due: &Due| {
        let id = due.decision_id;
        let is_ours = claims.claim(id);
        if is_ours {
            tracing::info!("moderation decision id={id} recorded");
        } else {
            tracing::error!("moderation decision id={id} was being sent already: not sent twice");
        }
        is_ours
    };
    send_all(app, due.into_iter().filter(is_ours).collect());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_at_a_letter() {
        assert_eq!(excerpt(""), None);
        let whole = "é".repeat(300);
        assert_eq!(excerpt(&whole), Some(whole.clone()));
        let cut = excerpt(&format!("{whole}é")).expect("an excerpt");
        assert_eq!(cut, format!("{}…", "é".repeat(299)));
    }
}
