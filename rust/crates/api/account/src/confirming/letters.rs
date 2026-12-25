/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.378580
+ Revised: 	2026/12/25 15:41:02.910421
*/

//! What the e-mails with a code say.

use renar_outside_mail::{Letter, Sender};
use renar_platform_database::SiteSettings;

use super::Purpose;
use crate::pages;

const fn subject(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Register => "Confirm your Renar account",
        Purpose::ChangeAuthorize => "Confirm your Renar email change",
        Purpose::ChangeConfirm => "Confirm your new Renar email address",
    }
}

const fn intro(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Register => "Welcome to Renar! Use the code below to confirm your account.",
        Purpose::ChangeAuthorize => {
            "We received a request to change the email address on your Renar account. \
             Use the code below to authorize the change."
        }
        Purpose::ChangeConfirm => "Use the code below to confirm your new email address on Renar.",
    }
}

/// The e-mail that takes a code to an address.
pub fn letter(site: &SiteSettings, (to, code): (String, &str), purpose: Purpose) -> Letter {
    let minutes = site.confirmation_code_ttl_minutes;
    let intro = intro(purpose);
    Letter {
        from: Sender {
            name: site.email_sender_name.clone(),
            address: site.email_sender_address.clone(),
        },
        to,
        subject: subject(purpose).to_owned(),
        html: pages::letter(intro, code, minutes),
        text: format!(
            "{intro}\n\nYour confirmation code is: {code}\n\nThis code expires in {minutes} minutes."
        ),
    }
}
