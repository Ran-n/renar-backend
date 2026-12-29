/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.603631
+ Revised: 	2026/12/29 09:20:36.688976
*/

//! The few web pages of this area, and the page an e-mail is. Their texts are files beside this
//! one; `{{name}}` in them is replaced.

use renar_api_shared::{escaped, filled};

const LETTER: &str = include_str!("pages/letter.html");
const LETTER_CODE: &str = include_str!("pages/letter_code.html");
const WIDGET: &str = include_str!("pages/widget.html");
const WIDGET_TAB: &str = include_str!("pages/widget_tab.html");
const DELETION: &str = include_str!("pages/deletion.html");
const DELETION_FORM: &str = include_str!("pages/deletion_form.html");
const DELETION_DONE: &str = include_str!("pages/deletion_done.html");
/// The logo in e-mails. It is in a public repository because mail programs fetch it without a
/// sign-in.
const LETTER_LOGO: &str =
    "https://raw.githubusercontent.com/Ran-n/media/main/companies/renar_2.png";

/// The page of a confirmation e-mail. Every value is the server's own.
pub fn code_letter(intro: &str, code: &str, minutes: i32) -> String {
    let ending = format!(
        "This code expires in {minutes} minutes. If you didn't request this, you can safely ignore this email."
    );
    letter(intro, &filled(LETTER_CODE, &[("code", code)]), &ending)
}

/// The page of an e-mail that only tells something.
pub fn notice_letter(intro: &str, ending: &str) -> String {
    letter(&escaped(intro), "", &escaped(ending))
}

/// The page of any e-mail: how it begins, the row in its middle, and its small print. All is HTML.
fn letter(intro: &str, middle: &str, ending: &str) -> String {
    let values = [
        ("logo_url", LETTER_LOGO),
        ("intro", intro),
        ("middle", middle),
        ("ending", ending),
    ];
    filled(LETTER, &values)
}

/// How the page of the Turnstile check looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Inside the app, on its own background.
    App,
    /// In a tab of a browser, where it must say whose it is.
    Tab,
}

/// The page that shows the Turnstile check and reports its token. A theme it doesn't know is dark.
pub fn widget(place: Place, (site_key, session): (&str, &str), theme: &str) -> String {
    let theme = match theme {
        "light" | "auto" => theme,
        _ => "dark",
    };
    let site_key = escaped(site_key);
    let widget = format!(
        "<div class=\"cf-turnstile\"\n       data-sitekey=\"{site_key}\"\n       \
         data-theme=\"{theme}\"\n       data-callback=\"onVerified\"></div>"
    );
    let [page, card, border, text] = if theme == "dark" {
        ["#161616", "#1f1f23", "#2a2a30", "#e4e4e7"]
    } else {
        ["#f4f4f5", "#ffffff", "#e4e4e7", "#27272a"]
    };
    let whole = match place {
        Place::App => WIDGET,
        Place::Tab => WIDGET_TAB,
    };
    let values = [
        ("widget", widget.as_str()),
        ("session", session),
        ("page", page),
        ("card", card),
        ("border", border),
        ("text", text),
    ];
    filled(whole, &values)
}

/// The form that asks for an account's deletion, with what went wrong last time.
pub fn deletion_form(problem: Option<&str>) -> String {
    let problem = problem.map(|problem| format!("<p class=\"error\">{}</p>", escaped(problem)));
    let body = format!("{DELETION_FORM}{}", problem.unwrap_or_default());
    filled(DELETION, &[("body", &body)])
}

/// What the form leads to.
pub fn deletion_done() -> String {
    filled(DELETION, &[("body", DELETION_DONE)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_someone_typed_can_only_be_text_in_a_page() {
        assert!(deletion_form(Some("<b>'\"&")).contains("&lt;b&gt;&#x27;&quot;&amp;"));
        assert!(!deletion_form(None).contains("class=\"error\""));
        let page = widget(Place::Tab, ("key\"<", "session"), "\"><script>");
        assert!(page.contains("data-sitekey=\"key&quot;&lt;\"") && page.contains("\"dark\""));
    }

    #[test]
    fn every_blank_of_a_page_is_filled_in() {
        let pages = [
            code_letter("Hello", "123456", 15),
            notice_letter("Hello", "Goodbye"),
            widget(Place::App, ("key", "session"), "light"),
            widget(Place::Tab, ("key", "session"), "auto"),
            deletion_form(None),
            deletion_done(),
        ];
        for page in pages {
            assert!(!page.contains("{{") && !page.contains("}}"), "{page}");
        }
    }
}
