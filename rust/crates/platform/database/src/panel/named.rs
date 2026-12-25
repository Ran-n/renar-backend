/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.394029
+ Revised: 	2026/12/25 18:01:51.394029
*/

//! Values that the database keeps by their names.

/// The database holds a name that this server doesn't know.
#[derive(Debug, thiserror::Error)]
#[error("{0:?} is no {1}")]
pub struct UnknownName(pub(super) String, pub(super) &'static str);

/// An enum each of whose values has a name in the database.
macro_rules! named {
    (
        $(#[$about:meta])*
        $kind:ident { $($(#[$each:meta])* $value:ident = $name:literal,)+ }
    ) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $kind { $($(#[$each])* $value,)+ }

        impl $kind {
            /// Every one, in the database's order.
            pub const ALL: &[Self] = &[$(Self::$value),+];

            /// How the database writes it.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$value => $name,)+ }
            }

            /// The one with this name.
            #[must_use]
            pub fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.name() == name)
            }
        }

        impl TryFrom<String> for $kind {
            type Error = $crate::panel::UnknownName;

            fn try_from(name: String) -> std::result::Result<Self, Self::Error> {
                let known = Self::named(&name);
                known.ok_or($crate::panel::named::UnknownName(name, stringify!($kind)))
            }
        }
    };
}

pub(super) use named;
