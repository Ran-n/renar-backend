/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.663530
+ Revised: 	2026/12/25 17:57:55.663530
*/

//! Where the browser goes after a sign-in.

use percent_encoding::percent_decode_str;

/// The page asked for before the sign-in, if it is one of the panel's; else its first one. The
/// sign-in must not send a browser anywhere else.
pub fn safe_next<'a>(target: &'a str, root: &'a str) -> &'a str {
    let is_inside = target
        .strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    // A browser resolves `..` also when it is percent-encoded.
    let path = target.split('?').next().unwrap_or_default();
    let decoded = percent_decode_str(path).decode_utf8_lossy();
    if is_inside && is_plain(target) && is_plain(&decoded) {
        target
    } else {
        root
    }
}

fn is_plain(address: &str) -> bool {
    let climbs = format!("{address}/").contains("/../");
    let is_odd = |sign: char| sign == '\\' || sign.is_ascii_control();
    !climbs && !address.contains("//") && !address.contains(is_odd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_of_the_panel_are_gone_to() {
        let kept = [
            "/admin",
            "/admin/",
            "/admin/users?q=a%20b&p=1",
            "/admin/a..b",
        ];
        for target in kept {
            assert_eq!(safe_next(target, "/admin"), target);
        }
        let others = [
            "",
            "/",
            "/administer",
            "//evil.example.com",
            "https://evil.example.com/admin",
            "/admin//evil.example.com",
            "/admin/../docs",
            "/admin/..",
            "/admin/.%2e/docs",
            "/admin/%2e%2E/docs",
            "/admin/%2Fevil",
            "/admin/\\evil",
            "/admin/%5cevil",
            "/admin/a\r\nSet-Cookie: x=1",
            "/admin/%0d%0aSet-Cookie:x",
        ];
        for target in others {
            assert_eq!(safe_next(target, "/admin"), "/admin", "{target}");
        }
        assert_eq!(safe_next("/admin/users", "/a/panel"), "/a/panel");
    }
}
