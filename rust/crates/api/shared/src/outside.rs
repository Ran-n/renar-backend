/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.188745
+ Revised: 	2026/12/29 17:07:23.207538
*/

//! What the server reaches outside itself, and how much work a password hash is.
//!
//! The server's own program takes [`Outside::real`]. Another program (the contract server) puts
//! its own in its place in code; no setting can.

use std::sync::Arc;

use renar_model_auth::HashCost;
use renar_outside_access::Access;
use renar_outside_leaks::{Leaks, NotSetUp};
use renar_outside_mail::{Brevo, Mailer};
use renar_outside_open_library::OpenLibrary;
use renar_outside_tmdb::Tmdb;
use renar_outside_turnstile::Turnstile;
use renar_outside_tvdb::Tvdb;
use renar_outside_wikidata::Wikidata;
use renar_platform_settings::Settings;

/// Who knows what films, series and books there are.
pub struct Catalogues {
    /// Films and series.
    pub tmdb: Tmdb,
    /// Series that an import names by their number there.
    pub tvdb: Tvdb,
    /// Books.
    pub open_library: OpenLibrary,
    /// Which films and series are based on which books.
    pub wikidata: Wikidata,
}

/// See the module.
pub struct Outside {
    /// Sends e-mail.
    pub mailer: Arc<dyn Mailer>,
    /// Checks that whoever signs up is a person.
    pub turnstile: Turnstile,
    /// Knows who passed the policy in front of the panel.
    pub access: Access,
    /// The work of a new password hash.
    pub hash_cost: HashCost,
    /// The catalogues.
    pub catalogues: Catalogues,
    /// Who shows that an episode leaked, or why nobody is asked.
    pub leaks: Result<Leaks, NotSetUp>,
}

impl Outside {
    /// The real services, with the keys of the settings. `version` is the server's: two of them ask
    /// their clients to say who they are.
    #[must_use]
    pub fn real(settings: &Settings, version: &str) -> Self {
        let agent = format!("Renar/{version} (+https://renar.breren.com)");
        Self {
            mailer: Arc::new(Brevo::new(settings.brevo_api_key.clone())),
            turnstile: Turnstile::default(),
            access: Access::of_team(&settings.admin.access_team_domain),
            hash_cost: HashCost::REAL,
            leaks: Leaks::new(&settings.leaks, agent.clone()),
            catalogues: Catalogues {
                tmdb: Tmdb::new(settings.tmdb_api_key.clone()),
                tvdb: Tvdb::new(settings.tvdb_api_key.clone()),
                open_library: OpenLibrary::new(agent.clone()),
                wikidata: Wikidata::new(agent),
            },
        }
    }
}
