/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.859077
+ Revised: 	2026/12/28 04:43:52.942356
*/

//! An IPv4 or IPv6 address as Python's `ipaddress` reads and writes it, but an IPv4 one written as an
//! IPv6 one is itself. Only such a one is ever banned, in one form, so a typo or a host name can't
//! land in the list.

pub use renar_model_guard::typed_address as canonical;

const NOT_ONE: &str = "ip must be an IPv4 or IPv6 address";

/// Whether it is one, as a rule of a field.
pub fn check(given: &str) -> Result<(), String> {
    canonical(given).map(drop).ok_or_else(|| NOT_ONE.to_owned())
}

#[cfg(test)]
mod tests {
    use super::canonical;

    /// The answers are those of `str(ipaddress.ip_address(given.strip()))`, but for the mapped one.
    #[test]
    fn an_address_is_written_as_python_writes_it() {
        let written = [
            (" 203.0.113.9 ", "203.0.113.9"),
            ("2001:DB8:0:0:0:0:0:9", "2001:db8::9"),
            ("::FFFF:1.2.3.4", "1.2.3.4"),
            ("::ffff:0:1.2.3.4", "::ffff:0:102:304"),
            ("::1.2.3.4", "::102:304"),
            ("64:ff9b::1.2.3.4", "64:ff9b::102:304"),
            ("2001:db8:0:0:1:0:0:1", "2001:db8::1:0:0:1"),
            ("1:0:0:2:0:0:0:3", "1:0:0:2::3"),
            ("fe80::1%eth0", "fe80::1%eth0"),
            ("\u{1f}::\n", "::"),
        ];
        for (given, expected) in written {
            assert_eq!(canonical(given).as_deref(), Some(expected), "{given:?}");
        }
        let none = [
            "example.org",
            "01.2.3.4",
            "1.2.3.4%1",
            "fe80::1%",
            "fe80::%a%b",
        ];
        for given in none.into_iter().chain(["1.2.3.4/32", "", "[::1]"]) {
            assert_eq!(canonical(given), None, "{given:?}");
        }
    }
}
