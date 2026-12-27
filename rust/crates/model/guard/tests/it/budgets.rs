/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.681496
+ Revised: 	2026/12/27 21:29:39.959192
*/

use renar_model_guard::{Budgets, Limits, Subject, is_nobodys};

use crate::{LIMITS, at};

const HERE: &str = "203.0.113.1";

fn elsewhere(host: u8) -> String {
    format!("198.51.100.{host}")
}

#[test]
fn one_address_gets_so_many_wrong_passwords_for_a_name() {
    let budgets = Budgets::default();
    let reserve = |ip: &str, second| {
        budgets
            .reserve((Subject::typed("Ana"), ip), &LIMITS, at(second))
            .map(|_| ())
    };
    assert_eq!(reserve(HERE, 0), Ok(()));
    assert_eq!(reserve(HERE, 10), Ok(()));
    assert_eq!(reserve(HERE, 20), Err(15 * 60 - 20 + 1));
    assert_eq!(reserve(&elsewhere(1), 20), Ok(()));
    // the first attempt is over fifteen minutes old, and the refused one never counted
    assert_eq!(reserve(HERE, 15 * 60 + 1), Ok(()));
}

#[test]
fn every_spelling_of_a_name_shares_its_budget_and_a_right_password_clears_it() {
    let budgets = Budgets::default();
    let reserve = |name| budgets.reserve((Subject::typed(name), HERE), &LIMITS, at(0));
    assert!(reserve("ana").is_ok() && reserve(" ANA ").is_ok() && reserve("аna").is_err());
    budgets.clear(&Subject::typed("Ana"), HERE);
    assert!(reserve("ana").is_ok());
}

#[test]
fn many_addresses_slow_a_password_but_stop_a_code() {
    let budgets = Budgets::default();
    let (login, code) = (Subject::Login(1), Subject::AuthenticatorCode(1));
    for host in 0..3 {
        assert!(!budgets.is_over_ceiling(&login, &LIMITS, at(0)));
        assert!(
            budgets
                .reserve((login.clone(), &elsewhere(host)), &LIMITS, at(0))
                .is_ok()
        );
        assert!(
            budgets
                .reserve((code.clone(), &elsewhere(host)), &LIMITS, at(0))
                .is_ok()
        );
    }
    assert!(budgets.is_over_ceiling(&login, &LIMITS, at(0)));
    assert!(budgets.reserve((login, HERE), &LIMITS, at(0)).is_ok());
    assert!(budgets.reserve((code, HERE), &LIMITS, at(0)).is_err());
}

#[test]
fn a_refund_takes_back_its_own_guess_only() {
    let budgets = Budgets::default();
    let reserve =
        |second| budgets.reserve((Subject::AuthenticatorCode(1), HERE), &LIMITS, at(second));
    let first = reserve(0).expect("the first");
    reserve(60).expect("the second");
    assert!(reserve(61).is_err());
    budgets.refund(&first);
    budgets.refund(&first);
    assert!(reserve(62).is_ok());
    assert_eq!(reserve(63).map(|_| ()), Err(15 * 60 + 60 - 63 + 1));
}

#[test]
fn a_budget_of_nothing_refuses_no_one_a_first_time() {
    let (budgets, limits) = (
        Budgets::default(),
        Limits {
            login_backoff_threshold: 0,
            ..LIMITS
        },
    );
    assert!(
        budgets
            .reserve((Subject::Login(1), HERE), &limits, at(0))
            .is_ok()
    );
}

#[test]
fn a_text_too_long_to_be_a_name_counts_too() {
    let budgets = Budgets::default();
    let reserve = |name: &str| budgets.reserve((Subject::typed(name), HERE), &LIMITS, at(0));
    let (long, other) = ("a".repeat(100_000), "b".repeat(100_000));
    assert!(reserve(&long).is_ok() && reserve(&long).is_ok() && reserve(&long).is_err());
    assert!(reserve(&other).is_ok());
    // What is kept of it doesn't grow with it.
    assert!(format!("{:?}", Subject::typed(&long)).len() < 200);
}

#[test]
fn a_name_is_measured_in_characters() {
    assert!(!is_nobodys(&"é".repeat(1000)) && is_nobodys(&"a".repeat(1001)));
    let long = Subject::panel(&"a".repeat(100_000));
    assert!(format!("{long:?}").len() < 200);
}

#[test]
fn the_panels_sign_in_has_a_budget_of_its_own_and_an_admin_can_forget_one_whole() {
    let budgets = Budgets::default();
    let reserve = |subject: &Subject, ip: &str| {
        let guess = budgets.reserve((subject.clone(), ip), &LIMITS, at(0));
        guess.is_ok()
    };
    let (panel, typed) = (Subject::panel(" ANA"), Subject::typed("ana"));
    assert!(reserve(&panel, HERE) && reserve(&Subject::panel("ana"), HERE));
    assert!(!reserve(&panel, HERE) && reserve(&typed, HERE));
    for host in 0..3 {
        assert!(reserve(&panel, &elsewhere(host)) && reserve(&panel, &elsewhere(host)));
    }
    budgets.reset(&panel);
    assert!(reserve(&panel, HERE) && reserve(&panel, &elsewhere(0)));
    assert!(!budgets.is_over_ceiling(&panel, &LIMITS, at(0)));
}

#[test]
fn another_address_of_the_same_network_is_no_new_guess() {
    let budgets = Budgets::default();
    let reserve = |ip| budgets.reserve((Subject::typed("ana"), ip), &LIMITS, at(0));
    assert!(reserve("2001:db8::1").is_ok() && reserve("2001:db8::2").is_ok());
    assert!(reserve("2001:db8::3").is_err());
    assert!(reserve("2001:db8:0:1::3").is_ok());
    budgets.clear(&Subject::typed("ana"), "2001:db8::9");
    assert!(reserve("2001:db8::3").is_ok());
}
