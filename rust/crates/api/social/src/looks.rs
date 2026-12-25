/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.205321
+ Revised: 	2026/12/25 17:08:54.434876
*/

//! How an account looks beside what it wrote: its name, picture, badge, colours and marks.

use chrono::Utc;
use renar_platform_database::Perks;
use renar_platform_database::social::Author;
use serde::Serialize;

/// The badge and colours. Colours and the banner show only while the account is premium and the
/// site has the perk on; the stored choice survives a lapse.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Flair {
    badge: Option<&'static str>,
    ring_color: Option<String>,
    name_color: Option<String>,
    background: Option<String>,
    is_reviewer: bool,
    is_tester: bool,
}

/// Name, picture and flair. The empty one is a placeholder's, which is nobody.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Look {
    username: Option<String>,
    avatar: Option<String>,
    #[serde(flatten)]
    flair: Flair,
}

fn picture(hash: &str) -> String {
    format!("/images/{hash}")
}

/// An account's flair.
pub fn flair(author: &Author, perks: Perks) -> Flair {
    let premium = author.premium_until.is_some_and(|until| until > Utc::now());
    let styled = premium && perks.style;
    let badge = if author.verified {
        "verified"
    } else {
        "premium"
    };
    let background = author
        .background_hash
        .as_deref()
        .filter(|_| premium && perks.background);
    Flair {
        badge: premium.then_some(badge),
        ring_color: author.ring_color.clone().filter(|_| styled),
        name_color: author.name_color.clone().filter(|_| styled),
        background: background.map(picture),
        is_reviewer: author.is_reviewer,
        is_tester: author.tester_since.is_some(),
    }
}

/// An account's look, or nobody's.
pub fn look(author: Option<&Author>, perks: Perks) -> Look {
    let Some(author) = author else {
        return Look::default();
    };
    Look {
        username: Some(author.username.clone()),
        avatar: author.avatar_hash.as_deref().map(picture),
        flair: flair(author, perks),
    }
}
