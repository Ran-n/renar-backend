/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.716307
+ Revised: 	2026/12/25 16:38:37.951763
*/

//! The three kinds of titles.

/// A kind of title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A film.
    #[default]
    Film,
    /// A series.
    Series,
    /// A book.
    Book,
}

impl Kind {
    /// The names the catalogue's routes use.
    pub const NAMED: [(&'static str, Self); 3] = [
        ("film", Self::Film),
        ("series", Self::Series),
        ("book", Self::Book),
    ];
    /// The names the library's routes and the database use.
    pub const STORED: [(&'static str, Self); 3] = [
        ("film", Self::Film),
        ("tv_show", Self::Series),
        ("book", Self::Book),
    ];

    /// Its name in the catalogue's answers.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Film => "film",
            Self::Series => "series",
            Self::Book => "book",
        }
    }

    /// Its name in the library's answers and in the database.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Film => "film",
            Self::Series => "tv_show",
            Self::Book => "book",
        }
    }

    /// The kind with this name in the database.
    #[must_use]
    pub fn of_stored(name: &str) -> Option<Self> {
        let named = Self::STORED.iter().find(|(known, _)| *known == name);
        named.map(|(_, kind)| *kind)
    }

    /// Its part of an address at TMDB, which has no books.
    #[must_use]
    pub const fn at_tmdb(self) -> Option<&'static str> {
        match self {
            Self::Film => Some("movie"),
            Self::Series => Some("tv"),
            Self::Book => None,
        }
    }
}

/// A kind the database names that this server doesn't know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKind(String);

impl std::fmt::Display for UnknownKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no kind of title is called {:?}", self.0)
    }
}

impl std::error::Error for UnknownKind {}

impl TryFrom<String> for Kind {
    type Error = UnknownKind;

    fn try_from(name: String) -> Result<Self, UnknownKind> {
        Self::of_stored(&name).ok_or(UnknownKind(name))
    }
}
