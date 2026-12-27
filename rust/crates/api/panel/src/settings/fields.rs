/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.462647
+ Revised: 	2026/12/27 21:29:37.763377
*/

//! The fields of the settings form, each named as its column is. The order is that of the form's
//! problems.

use renar_api_shared::{Fields, Flag, Problem, Rule, Text, Whole};
use renar_model_auth::strip;
use serde_json::Value;

/// What a setting is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// On or off. A box that isn't ticked isn't sent, so a missing one is off.
    Switch,
    /// A whole number between these.
    Number(i64, i64),
    /// A list, typed as one text with commas.
    List,
    /// The name that e-mail comes from.
    Name,
    /// The address that e-mail comes from.
    Address,
}

const NAME_MOST: usize = 100;
const ADDRESS_MOST: usize = 200;

/// The least any limit could be before some had a higher one, so a stored value may be this low.
const LEAST_STORED: i64 = 1;

/// Every setting. The least of a limit keeps the server usable: with one request a minute, or a ban
/// for the first unknown path, nobody could open the panel to undo it.
const SETTINGS: [(&str, Kind); 27] = [
    ("registration_open", Kind::Switch),
    ("invite_only", Kind::Switch),
    ("turnstile_enabled", Kind::Switch),
    ("turnstile_dev_hostnames", Kind::List),
    ("email_confirmation_enabled", Kind::Switch),
    ("rate_limit_per_minute", Kind::Number(60, 100_000)),
    ("flood_ban_per_minute", Kind::Number(120, 100_000)),
    ("auth_rate_limit_per_minute", Kind::Number(5, 10_000)),
    ("register_per_hour_per_ip", Kind::Number(1, 10_000)),
    ("username_check_per_minute", Kind::Number(1, 10_000)),
    ("login_backoff_threshold", Kind::Number(3, 1000)),
    ("login_backoff_account_threshold", Kind::Number(5, 10_000)),
    ("login_backoff_minutes", Kind::Number(1, 10_080)),
    ("probe_ban_threshold", Kind::Number(5, 1000)),
    ("probe_window_minutes", Kind::Number(1, 1440)),
    ("ban_minutes", Kind::Number(1, 1440)),
    ("strike_ban_threshold", Kind::Number(3, 100)),
    ("trust_proxy_headers", Kind::Switch),
    ("exempt_ips", Kind::List),
    ("tmdb_db_cache_hours", Kind::Number(1, 8760)),
    ("email_sender_name", Kind::Name),
    ("email_sender_address", Kind::Address),
    ("confirmation_code_ttl_minutes", Kind::Number(1, 1440)),
    ("email_confirmation_grace_days", Kind::Number(1, 365)),
    ("unconfirmed_account_cleanup_days", Kind::Number(1, 365)),
    ("username_cooldown_days", Kind::Number(0, 365)),
    ("deletion_grace_days", Kind::Number(1, 365)),
];

/// The names of the settings.
pub const NAMES: [&str; SETTINGS.len()] = {
    let mut names = [""; SETTINGS.len()];
    let mut at = 0;
    while at < names.len() {
        names[at] = SETTINGS[at].0;
        at += 1;
    }
    names
};

/// The least and the most a number may be.
pub fn bounds(name: &str) -> (i64, i64) {
    let kinds = SETTINGS.iter().find(|(known, _)| *known == name);
    match kinds {
        Some((_, Kind::Number(least, most))) => (*least, *most),
        _ => (0, i64::MAX),
    }
}

/// What a number is read by. Its least is asked only of one that changes, once it is known what is
/// stored: one from before it had that least must not keep the rest of the page from being saved.
fn number(least: i64, most: i64) -> Whole {
    Whole::between(least.min(LEAST_STORED), most)
}

/// A text whose spaces round it are gone before anything else looks at it.
struct Stripped(Text);

impl Rule for Stripped {
    type Out = String;

    fn read(&self, given: &Value) -> Result<String, Vec<Problem>> {
        let stripped = given.as_str().map(|text| Value::from(strip(text)));
        self.0.read(stripped.as_ref().unwrap_or(given))
    }
}

/// Whether it reads as an address: one `@`, a dot in what follows, and no space. Letters go out in its
/// name and none come in, so the rule of an account's address isn't asked of it.
fn is_address(text: &str) -> bool {
    let is_part = |part: &str| !part.is_empty() && !part.contains(renar_model_auth::is_space);
    text.split_once('@').is_some_and(|(name, place)| {
        let dotted = place.char_indices().filter(|(_, sign)| *sign == '.');
        let mut cuts = dotted.map(|(at, _)| (at, at + 1));
        is_part(name)
            && is_part(place)
            && !place.contains('@')
            && cuts.any(|(before, after)| before > 0 && after < place.len())
    })
}

fn check_address(text: &str) -> Result<(), String> {
    if is_address(text) {
        Ok(())
    } else {
        Err("not an e-mail address".to_owned())
    }
}

/// An address. What is wrong with it is told of it as it was typed.
struct Address;

impl Rule for Address {
    type Out = String;

    fn read(&self, given: &Value) -> Result<String, Vec<Problem>> {
        let address = Stripped(Text::storable().at_most(ADDRESS_MOST)).read(given)?;
        let refused = |why: String| vec![Problem::refused(&why, given.clone())];
        check_address(&address).map_err(refused)?;
        Ok(address)
    }
}

fn sender_name() -> Stripped {
    Stripped(Text::storable().long(1, NAME_MOST))
}

/// One setting as somebody typed it, or what is wrong with it; nothing when there is none of this
/// name.
pub fn checked(name: &str, typed: &str) -> Option<(&'static str, Result<Value, Vec<Problem>>)> {
    let (name, kind) = SETTINGS.into_iter().find(|(known, _)| *known == name)?;
    let typed = Value::from(typed);
    let value = match kind {
        Kind::Switch => Flag.read(&typed).map(Value::from),
        Kind::Number(least, most) => number(least, most).read(&typed).map(Value::from),
        Kind::List => Text::storable().read(&typed).map(Value::from),
        Kind::Name => sender_name().read(&typed).map(Value::from),
        Kind::Address => Address.read(&typed).map(Value::from),
    };
    Some((name, value))
}

/// Every setting as it was submitted.
#[derive(Default)]
pub struct Submitted(pub Vec<(&'static str, Value)>);

impl Submitted {
    pub fn read(form: &mut Fields) -> Self {
        let read = |(field, kind)| {
            let value = match kind {
                Kind::Switch => Value::from(form.or(field, &Flag, false)),
                Kind::Number(least, most) => {
                    Value::from(form.required(field, &number(least, most)))
                }
                Kind::List => Value::from(form.or(field, &Text::storable(), String::new())),
                Kind::Name => Value::from(form.required(field, &sender_name())),
                Kind::Address => Value::from(form.required(field, &Address)),
            };
            (field, value)
        };
        Self(SETTINGS.into_iter().map(read).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_stripped_before_it_is_counted_and_looked_at() {
        let read = |text: &str| Address.read(&Value::from(text));
        assert_eq!(read(" a@b.c ").ok().as_deref(), Some("a@b.c"));
        let long = format!("{}@b.c", "a".repeat(ADDRESS_MOST - 4));
        assert!(read(&format!("  {long}  ")).is_ok());
        assert!(read(&format!("a{long}")).is_err());
        let told = read(" nobody ").expect_err("no address");
        let told = serde_json::to_value(told).expect("problems serialise");
        assert_eq!(told[0]["input"], " nobody ");
        assert_eq!(told[0]["msg"], "Value error, not an e-mail address");
    }

    #[test]
    fn an_address_has_a_name_and_a_dotted_place() {
        for good in ["a@b.c", "a.b@c.d.e", "é@b.c", "a@.b.c"] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "a", "a@b", "@b.c", "a@b.", "a@.b", "a b@c.d", "a@b@c.d", "a@b .c", "",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn a_number_has_its_bounds() {
        assert_eq!(bounds("strike_ban_threshold"), (3, 100));
        assert_eq!(bounds("username_cooldown_days"), (0, 365));
    }
}
