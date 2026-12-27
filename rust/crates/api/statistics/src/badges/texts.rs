/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.895405
+ Revised: 	2026/12/25 17:24:59.034207
*/

//! The notification of an earned badge, in every language of the app. English is the fallback.

use super::catalog::Badge;

/// What one language says. The names are those of the catalogue, in its order.
struct Language {
    code: &'static str,
    earned: &'static str,
    days: &'static str,
    tiers: [&'static str; 3],
    names: [&'static str; 6],
}

const ENGLISH: Language = Language {
    code: "en",
    earned: "Badge earned",
    days: "days in a row",
    tiers: ["Bronze", "Silver", "Gold"],
    names: [
        "On air",
        "Binge",
        "Premiere night",
        "Finale",
        "Daily streak",
        "All year round",
    ],
};

const OTHERS: [Language; 4] = [
    Language {
        code: "gl",
        earned: "Conseguiches unha insignia",
        days: "días seguidos",
        tiers: ["Bronce", "Prata", "Ouro"],
        names: [
            "En antena",
            "Maratón",
            "Noite de estrea",
            "Gran final",
            "Racha diaria",
            "Todo o ano",
        ],
    },
    Language {
        code: "pt",
        earned: "Ganhou uma insígnia",
        days: "dias seguidos",
        tiers: ["Bronze", "Prata", "Ouro"],
        names: [
            "No ar",
            "Maratona",
            "Noite de estreia",
            "Grande final",
            "Sequência diária",
            "O ano inteiro",
        ],
    },
    Language {
        code: "es",
        earned: "Has conseguido una insignia",
        days: "días seguidos",
        tiers: ["Bronce", "Plata", "Oro"],
        names: [
            "En antena",
            "Maratón",
            "Noche de estreno",
            "Gran final",
            "Racha diaria",
            "Todo el año",
        ],
    },
    Language {
        code: "eo",
        earned: "Vi gajnis insignon",
        days: "sinsekvaj tagoj",
        tiers: ["Bronzo", "Arĝento", "Oro"],
        names: [
            "En elsendo",
            "Maratono",
            "Premiera nokto",
            "Granda finalo",
            "Ĉiutaga sinsekvo",
            "La tutan jaron",
        ],
    },
];

/// The title and the body of the notification of a tier. `about` names the title it was earned
/// with, when the badge is about one.
pub fn message(
    language: &str,
    (badge, tier): (&Badge, i32),
    about: Option<&str>,
) -> (String, String) {
    let code = language
        .split('-')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let words = OTHERS.iter().find(|words| words.code == code);
    let words = words.unwrap_or(&ENGLISH);
    let place = super::catalog::CATALOG
        .iter()
        .position(|known| known == badge);
    let name = place.and_then(|place| words.names.get(place));
    let title = format!("{}: {}", words.earned, name.copied().unwrap_or(badge.code));
    let level = if badge.is_streak() {
        format!("{tier} {}", words.days)
    } else if badge.is_year() {
        tier.to_string()
    } else {
        let tier = usize::try_from(tier - 1).ok();
        let tier = tier.and_then(|tier| words.tiers.get(tier));
        tier.copied().unwrap_or_default().to_owned()
    };
    let body = match about.filter(|about| !about.is_empty()) {
        Some(about) => format!("{about} · {level}"),
        None => level,
    };
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::{ENGLISH, OTHERS, message};
    use crate::badges::catalog::{BINGE, DAILY_STREAK, YEAR};

    #[test]
    fn a_language_nobody_wrote_is_english() {
        let said = message("gl-ES", (&BINGE, 2), Some("Larkhollow"));
        let galician = ("Conseguiches unha insignia: Maratón", "Larkhollow · Prata");
        assert_eq!((said.0.as_str(), said.1.as_str()), galician);
        let said = message("fr", (&DAILY_STREAK, 30), None);
        let english = ("Badge earned: Daily streak", "30 days in a row");
        assert_eq!((said.0.as_str(), said.1.as_str()), english);
        let said = message("gl", (&YEAR, 2026), None);
        let galician = ("Conseguiches unha insignia: Todo o ano", "2026");
        assert_eq!((said.0.as_str(), said.1.as_str()), galician);
    }

    #[test]
    fn every_badge_and_tier_has_a_name_in_every_language() {
        for words in OTHERS.iter().chain([&ENGLISH]) {
            let said = [words.earned, words.days].into_iter();
            let mut said = said.chain(words.names).chain(words.tiers);
            assert!(said.all(|word| !word.is_empty()), "{}", words.code);
        }
    }
}
