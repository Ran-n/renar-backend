/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.071097
+ Revised: 	2026/12/25 16:38:38.478144
*/

//! Where people watch that no catalogue lists: a disc, a file, a television channel, a server at
//! home. They are rows like the streaming services, so a watch names them the same way, with
//! numbers of Renar's own, far above the catalogue's and never used again.

const PLEX: &str = "plex";

/// One of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnService {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub name: &'static str,
    /// What the app knows it by, for its icon and its name in the app's language.
    pub mark: &'static str,
}

const fn own(id: i32, name: &'static str, mark: &'static str) -> OwnService {
    OwnService { id, name, mark }
}

/// All of them, in the order they are listed.
pub const OWN_SERVICES: [OwnService; 8] = [
    own(1_000_001, "TV channel", "broadcast"),
    own(1_000_002, "Disc", "disc"),
    own(1_000_003, "File", "file"),
    own(1_000_004, "Pirated", "pirated"),
    own(1_000_005, "Jellyfin", "jellyfin"),
    own(1_000_006, "Emby", "emby"),
    own(1_000_007, "Kodi", "kodi"),
    own(1_000_008, "Other", "other"),
];

/// The one with this number.
#[must_use]
pub fn own_service(id: i32) -> Option<&'static OwnService> {
    OWN_SERVICES.iter().find(|service| service.id == id)
}

/// The mark of a service, none for a streaming one. Plex keeps the catalogue's row, which stands
/// for both its server and its channels.
#[must_use]
pub fn mark_of(id: i32, name: &str) -> Option<&'static str> {
    let own = own_service(id).map(|service| service.mark);
    own.or_else(|| name.eq_ignore_ascii_case(PLEX).then_some(PLEX))
}
