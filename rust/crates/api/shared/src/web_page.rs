/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 05:43:48.759105
+ Revised: 	2026/12/27 05:43:48.759105
*/

//! Web pages whose text is a file of the program with `{{name}}` in it.

/// A text as it stands in a page.
#[must_use]
pub fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// `page` with each `{{name}}` replaced by its value, in one pass: a value is never searched for names. What a person
/// or a catalogue wrote goes through [`escaped`] first. A name without a value stays as it is.
#[must_use]
pub fn filled(page: &str, values: &[(&str, &str)]) -> String {
    let mut parts = page.split("{{");
    let mut whole = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let known = part.split_once("}}").and_then(|(name, rest)| {
            let value = values.iter().find(|(known, _)| *known == name)?;
            Some((value.1, rest))
        });
        if let Some((value, rest)) = known {
            whole.push_str(value);
            whole.push_str(rest);
        } else {
            whole.push_str("{{");
            whole.push_str(part);
        }
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::{escaped, filled};

    #[test]
    fn a_value_is_put_in_and_never_searched() {
        let page = filled("<p>{{a}}, {{b}} {{c}}</p>", &[("a", "{{b}}"), ("b", "2")]);
        assert_eq!(page, "<p>{{b}}, 2 {{c}}</p>");
    }

    #[test]
    fn markup_in_a_text_is_only_text() {
        let text = escaped("<b onclick=\"x('&')\">");
        assert_eq!(text, "&lt;b onclick=&quot;x(&#x27;&amp;&#x27;)&quot;&gt;");
    }
}
