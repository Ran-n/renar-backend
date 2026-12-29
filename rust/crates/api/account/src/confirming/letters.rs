/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.378580
+ Revised: 	2026/12/29 09:20:36.844976
*/

//! What the e-mails to an account's addresses say.

use renar_outside_mail::{Letter, Sender};
use renar_platform_database::SiteSettings;

use super::Purpose;
use crate::pages;

const fn subject(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Register => "Confirm your Renar account",
        Purpose::Change => "Confirm your new Renar email address",
    }
}

const fn intro(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Register => "Welcome to Renar! Use the code below to confirm your account.",
        Purpose::Change => "Use the code below to confirm your new email address on Renar.",
    }
}

fn sender(site: &SiteSettings) -> Sender {
    Sender {
        name: site.email_sender_name.clone(),
        address: site.email_sender_address.clone(),
    }
}

/// The e-mail that takes a code to an address.
pub fn code(site: &SiteSettings, (to, code): (String, &str), purpose: Purpose) -> Letter {
    let minutes = site.confirmation_code_ttl_minutes;
    let intro = intro(purpose);
    Letter {
        from: sender(site),
        to,
        subject: subject(purpose).to_owned(),
        html: pages::code_letter(intro, code, minutes),
        text: format!(
            "{intro}\n\nYour confirmation code is: {code}\n\nThis code expires in {minutes} minutes."
        ),
    }
}

/// The e-mail to the address an account had, once it has another. It doesn't say which: whoever reads
/// this may no longer be the owner.
pub fn moved(site: &SiteSettings, to: String, username: &str) -> Letter {
    let intro = format!(
        "The email address of your Renar account {username} was changed. It now has another one, \
         and this one no longer signs in."
    );
    let ending = "If it was you, there is nothing to do. If it wasn't, somebody knows your password: \
        write to privacy@renar.app.";
    Letter {
        from: sender(site),
        to,
        subject: "Your Renar email address was changed".to_owned(),
        html: pages::notice_letter(&intro, ending),
        text: format!("{intro}\n\n{ending}"),
    }
}
