/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.858691
+ Revised: 	2026/12/25 16:38:38.128672
*/

//! Which films and series are based on which books.

/// How near a film or series is to a book, said from the book's side. The first is the closest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Closeness {
    /// It is based on this very book.
    Direct,
    /// It is based on a part of it.
    Part,
    /// It is based on the whole it is a part of.
    Whole,
}

impl Closeness {
    /// Its name, in answers, in the database and at Wikidata's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Part => "part",
            Self::Whole => "whole",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let all = [Self::Direct, Self::Part, Self::Whole];
        all.into_iter().find(|one| one.name() == name)
    }
}
