/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.895405
+ Revised: 	2026/12/29 17:45:09.944548
*/

//! The notification of an earned badge, in every language of the app. English is the fallback.

use super::catalog::Badge;

/// The levels that are feminine in Galician, Portuguese and Spanish: Wood, Silver and Emerald.
/// Platinum is only in Portuguese.
const FEMININE: [i32; 3] = [2, 5, 8];
const PLATINUM: i32 = 7;

/// What one language says. The names are those of the catalogue, in its order.
struct Language {
    code: &'static str,
    earned: &'static str,
    days: &'static str,
    levels: [&'static str; 11],
    /// For a level whose owner has all that a show allows: of a masculine one, and of a feminine one.
    complete: [&'static str; 2],
    names: [&'static str; 8],
}

const ENGLISH: Language = Language {
    code: "en",
    earned: "Badge earned",
    days: "days in a row",
    levels: [
        "Unranked", "Wood", "Iron", "Bronze", "Silver", "Gold", "Platinum", "Emerald", "Ruby",
        "Diamond", "Eclipse",
    ],
    complete: ["complete", "complete"],
    names: [
        "On air",
        "Binge",
        "Premiere night",
        "Finale",
        "Time Traveller",
        "Fresh from the Future",
        "Daily streak",
        "All year round",
    ],
};

const OTHERS: [Language; 4] = [
    Language {
        code: "gl",
        earned: "Conseguiches unha insignia",
        days: "días seguidos",
        levels: [
            "Sen rango",
            "Madeira",
            "Ferro",
            "Bronce",
            "Prata",
            "Ouro",
            "Platino",
            "Esmeralda",
            "Rubí",
            "Diamante",
            "Eclipse",
        ],
        complete: ["completo", "completa"],
        names: [
            "En antena",
            "Maratón",
            "Noite de estrea",
            "Gran final",
            "Viaxeiro no tempo",
            "Recén chegado do futuro",
            "Racha diaria",
            "Todo o ano",
        ],
    },
    Language {
        code: "pt",
        earned: "Ganhou uma insígnia",
        days: "dias seguidos",
        levels: [
            "Sem nível",
            "Madeira",
            "Ferro",
            "Bronze",
            "Prata",
            "Ouro",
            "Platina",
            "Esmeralda",
            "Rubi",
            "Diamante",
            "Eclipse",
        ],
        complete: ["completo", "completa"],
        names: [
            "No ar",
            "Maratona",
            "Noite de estreia",
            "Grande final",
            "Viajante no tempo",
            "Acabado de chegar do futuro",
            "Sequência diária",
            "O ano inteiro",
        ],
    },
    Language {
        code: "es",
        earned: "Has conseguido una insignia",
        days: "días seguidos",
        levels: [
            "Sin rango",
            "Madera",
            "Hierro",
            "Bronce",
            "Plata",
            "Oro",
            "Platino",
            "Esmeralda",
            "Rubí",
            "Diamante",
            "Eclipse",
        ],
        complete: ["completo", "completa"],
        names: [
            "En antena",
            "Maratón",
            "Noche de estreno",
            "Gran final",
            "Viajero en el tiempo",
            "Recién llegado del futuro",
            "Racha diaria",
            "Todo el año",
        ],
    },
    Language {
        code: "eo",
        earned: "Vi gajnis insignon",
        days: "sinsekvaj tagoj",
        levels: [
            "Senranga", "Ligno", "Fero", "Bronzo", "Arĝento", "Oro", "Plateno", "Smeraldo",
            "Rubeno", "Diamanto", "Eklipso",
        ],
        complete: ["kompleta", "kompleta"],
        names: [
            "En elsendo",
            "Maratono",
            "Premiera nokto",
            "Granda finalo",
            "Tempovojaĝanto",
            "Ĵus el la estonteco",
            "Ĉiutaga sinsekvo",
            "La tutan jaron",
        ],
    },
];

/// How much of a level its owner has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// The level.
    Reached,
    /// All that the show allows.
    Complete,
}

impl Language {
    /// The name of a level, and that its owner has all of it when they do.
    fn level(&self, rank: i32, extent: Extent) -> String {
        let place = usize::try_from(rank - 1).ok();
        let name = place.and_then(|place| self.levels.get(place));
        let name = name.copied().unwrap_or_default();
        if extent == Extent::Reached {
            return name.to_owned();
        }
        let is_feminine = FEMININE.contains(&rank) || (rank == PLATINUM && self.code == "pt");
        let word = self.complete[usize::from(is_feminine)];
        format!("{name} {word}")
    }
}

/// What was reached: a tier of a badge, and whether its owner has all that the show allows.
#[derive(Debug, Clone, Copy)]
pub struct Reached<'a> {
    pub badge: &'a Badge,
    pub tier: i32,
    pub extent: Extent,
}

/// The title and the body of the notification of a level. `about` names the title it was earned
/// with, when the badge is about one.
pub fn message(language: &str, reached: Reached<'_>, about: Option<&str>) -> (String, String) {
    let Reached { badge, tier, .. } = reached;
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
    let level = badge
        .rank(tier)
        .map(|rank| words.level(rank, reached.extent));
    let level = match level {
        Some(level) if badge.is_streak() => format!("{level} · {tier} {}", words.days),
        Some(level) => level,
        None => tier.to_string(),
    };
    let body = match about.filter(|about| !about.is_empty()) {
        Some(about) => format!("{about} · {level}"),
        None => level,
    };
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::{ENGLISH, Extent, OTHERS, Reached, message};
    use crate::badges::catalog::{
        BINGE, Badge, DAILY_STREAK, FRESH_FROM_THE_FUTURE, ON_AIR, TIME_TRAVELLER, YEAR,
    };

    fn said(language: &str, (badge, tier): (&Badge, i32), extent: Extent) -> (String, String) {
        let reached = Reached {
            badge,
            tier,
            extent,
        };
        let about = badge.is_of_title().then_some("Larkhollow");
        message(language, reached, about)
    }

    #[test]
    fn a_language_nobody_wrote_is_english() {
        for (language, reached, title, body) in [
            (
                "gl-ES",
                (&BINGE, 5),
                "Conseguiches unha insignia: Maratón",
                "Larkhollow · Prata",
            ),
            (
                "fr",
                (&DAILY_STREAK, 30),
                "Badge earned: Daily streak",
                "Bronze · 30 days in a row",
            ),
            (
                "gl",
                (&YEAR, 2026),
                "Conseguiches unha insignia: Todo o ano",
                "2026",
            ),
        ] {
            let said = said(language, reached, Extent::Reached);
            assert_eq!((said.0.as_str(), said.1.as_str()), (title, body));
        }
    }

    #[test]
    fn a_complete_level_says_so_as_its_name_asks() {
        for (language, tier, body) in [
            ("en", 4, "Bronze complete"),
            ("gl", 6, "Ouro completo"),
            ("gl", 5, "Prata completa"),
            ("es", 7, "Platino completo"),
            ("pt", 7, "Platina completa"),
            ("eo", 6, "Oro kompleta"),
        ] {
            let said = said(language, (&ON_AIR, tier), Extent::Complete);
            assert_eq!(said.1, format!("Larkhollow · {body}"));
        }
    }

    #[test]
    fn every_badge_and_level_has_a_name_in_every_language() {
        for words in OTHERS.iter().chain([&ENGLISH]) {
            let said = [words.earned, words.days].into_iter().chain(words.names);
            let mut said = said.chain(words.levels).chain(words.complete);
            assert!(said.all(|word| !word.is_empty()), "{}", words.code);
        }
    }

    /// The names say it with time travel; the other words are for the panel.
    #[test]
    fn no_text_speaks_of_leaks() {
        let words = ["leak", "filtr", "filtraci", "vazad", "vazou", "pira", "lik"];
        for language in ["en", "gl", "es", "pt", "eo"] {
            for badge in [&TIME_TRAVELLER, &FRESH_FROM_THE_FUTURE] {
                let (title, body) = said(language, (badge, 1), Extent::Reached);
                let text = format!("{title} {body}").to_lowercase();
                assert!(!words.iter().any(|word| text.contains(word)), "{text}");
            }
        }
    }
}
