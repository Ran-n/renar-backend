/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.420774
+ Revised: 	2026/12/29 17:07:24.595518
*/

//! What a test's server reaches outside itself: nobody, unless the test names someone.

use std::sync::Arc;

use renar_api_shared::{Catalogues, Outside};
use renar_model_auth::HashCost;
use renar_outside_access::Access;
use renar_outside_leaks::NotSetUp;
use renar_outside_mail::{Letter, MailStatus, Mailer, Sending};
use renar_outside_open_library::OpenLibrary;
use renar_outside_tmdb::Tmdb;
use renar_outside_turnstile::Turnstile;
use renar_outside_tvdb::Tvdb;
use renar_outside_wikidata::Wikidata;
use renar_platform_settings::Secret;

/// A port nothing listens on.
const NOBODY: &str = "http://127.0.0.1:9";

/// Sends nothing.
struct Silent;

impl Mailer for Silent {
    fn send(&self, _letter: Letter) -> Sending<'_> {
        Box::pin(std::future::ready(MailStatus::Sent))
    }
}

/// The film and the book catalogue at these addresses, and nobody else.
pub fn catalogues((films, books): (&str, &str)) -> Outside {
    let agent = || "Renar/tests".to_owned();
    Outside {
        mailer: Arc::new(Silent),
        turnstile: Turnstile::at(NOBODY),
        access: Access::at(NOBODY, ""),
        hash_cost: HashCost::LEAST,
        leaks: Err(NotSetUp::NoProxy),
        catalogues: Catalogues {
            tmdb: Tmdb::at((films, films), Secret::new("made-up".to_owned())),
            tvdb: Tvdb::at((NOBODY, NOBODY), Secret::default()),
            open_library: OpenLibrary::at((books, books), agent()),
            wikidata: Wikidata::at(NOBODY, agent()),
        },
    }
}

/// Nobody at all.
pub fn nobody() -> Outside {
    catalogues((NOBODY, NOBODY))
}
