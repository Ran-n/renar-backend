/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.823931
+ Revised: 	2026/12/28 04:43:54.100083
*/

use renar_model_guard::{Barred, Door, Pass, Visit};

use crate::{LIMITS, at};

const IP: &str = "203.0.113.1";

fn visit(path: &str) -> Visit<'_> {
    Visit {
        ip: IP,
        is_post: true,
        path,
    }
}

#[test]
fn an_address_waits_past_its_minute_and_is_banned_for_a_flood() {
    let door = Door::default();
    let count = |second| door.count(visit("/x"), &LIMITS, at(second));
    let passes: Vec<_> = (0..6).map(count).collect();
    let wait = Pass::Wait(60);
    assert_eq!(
        passes,
        [Pass::In, Pass::In, Pass::In, wait, wait, Pass::Flood]
    );
    assert_eq!(door.count(visit("/health"), &LIMITS, at(6)), Pass::In);
    assert_eq!(count(100), Pass::In);
}

#[test]
fn guesses_registrations_and_username_checks_have_their_own_limits() {
    let door = Door::default();
    let count = |path, second| door.count(visit(path), &LIMITS, at(second));
    assert_eq!(count("/auth/login", 0), Pass::In);
    assert_eq!(count("/auth/login/code", 0), Pass::In);
    assert_eq!(count("/auth/login", 0), Pass::Wait(60));
    assert_eq!(count("/auth/register", 100), Pass::In);
    assert_eq!(count("/auth/register", 200), Pass::Wait(3600 - 100 + 1));
    let checks: Vec<_> = (300..304)
        .map(|second| count("/auth/username-available", second))
        .collect();
    assert_eq!(checks[..3], [Pass::In, Pass::In, Pass::UsernameBurst(59)]);
    // the fourth is over the ceiling every path shares
    assert_eq!(checks[3], Pass::Wait(60));
}

/// A guess at a password or a code, or a code mailed, is none of the ordinary requests.
#[test]
fn every_way_to_guess_or_to_have_a_code_mailed_is_counted_together() {
    for path in [
        "/auth/authenticator/begin",
        "/auth/authenticator/confirm",
        "/auth/resend-confirmation",
        "/auth/resend-confirmation-session",
        "/auth/change-unconfirmed-email",
        "/auth/change-unconfirmed-email-session",
    ] {
        let door = Door::default();
        let count = |path| door.count(visit(path), &LIMITS, at(0));
        assert_eq!([count("/auth/login"), count(path)], [Pass::In, Pass::In]);
        assert_eq!(count("/auth/login"), Pass::Wait(60), "{path}");
    }
}

#[test]
fn every_look_at_a_username_is_counted_together() {
    let door = Door::default();
    let look = |second| door.count_name_look(IP, &LIMITS, at(second));
    assert_eq!([look(0), look(1)], [Pass::In, Pass::In]);
    let check = door.count(visit("/auth/username-available"), &LIMITS, at(2));
    assert!(matches!(check, Pass::UsernameBurst(_)), "{check:?}");
}

#[test]
fn a_ban_ends_when_it_says_and_one_for_good_never_does() {
    let door = Door::default();
    door.ban_until(IP, at(100));
    door.ban_until(IP, at(50));
    assert_eq!(door.barred(IP, at(10)), Some(Barred::For(91)));
    assert_eq!(door.barred(IP, at(100)), None);
    door.ban([IP.to_owned()]);
    assert_eq!(door.barred(IP, at(1_000_000)), Some(Barred::ForGood));
    door.ban_until(IP, at(2_000_000));
    door.pardon(IP);
    let still = Some(Barred::For(1_000_001));
    assert_eq!(door.barred(IP, at(1_000_000)), still);
}

#[test]
fn only_one_request_of_a_flood_bans() {
    let door = Door::default();
    let first = door.start_banning(IP);
    assert!(first.is_some() && door.start_banning(IP).is_none());
    drop(first);
    let second = door.start_banning(IP).expect("the first gave up");
    door.ban_until(IP, at(10));
    drop(second);
    assert!(door.start_banning(IP).is_none());
    door.sweep(&LIMITS, at(11));
    assert!(door.start_banning(IP).is_some());
}

#[test]
fn walking_unknown_paths_earns_a_ban() {
    let door = Door::default();
    let probe = |second| door.count_probe(IP, &LIMITS, at(second));
    assert_eq!([probe(0), probe(1), probe(2)], [None, None, Some(3)]);
    assert_eq!(probe(601), Some(3));
    assert_eq!(probe(2000), None);
}

#[test]
fn idle_addresses_are_forgotten_and_busy_ones_kept() {
    let door = Door::default();
    for host in 0..10_001 {
        let ip = host.to_string();
        let count = |second| {
            door.count(
                Visit {
                    ip: &ip,
                    is_post: false,
                    path: "/x",
                },
                &LIMITS,
                at(second),
            )
        };
        assert_eq!(count(0), Pass::In);
        if host == 0 {
            assert_eq!([count(50), count(50)], [Pass::In, Pass::In]);
        }
    }
    door.sweep(&LIMITS, at(70));
    let busy = Visit {
        ip: "0",
        is_post: false,
        path: "/x",
    };
    assert_eq!(door.count(busy, &LIMITS, at(70)), Pass::In);
    assert_eq!(door.count(busy, &LIMITS, at(70)), Pass::Wait(60));
}

/// Whoever has one IPv6 address has all that begin with the same 64 bits.
#[test]
fn a_network_is_one_caller_however_its_addresses_are_written() {
    let door = Door::default();
    let count = |ip, second| {
        let visit = Visit {
            ip,
            is_post: false,
            path: "/x",
        };
        door.count(visit, &LIMITS, at(second))
    };
    let turns = [
        "2001:db8::1",
        "2001:db8::2",
        "2001:0DB8:0:0:9::",
        "2001:db8::4",
    ];
    let passes = turns.map(|ip| count(ip, 0));
    assert_eq!(passes, [Pass::In, Pass::In, Pass::In, Pass::Wait(60)]);
    assert_eq!(count("2001:db8:0:1::1", 0), Pass::In, "a neighbour");
    // A ban stored before networks counted has a whole address.
    door.ban(["2001:db8::1".to_owned()]);
    let is_barred = |ip| door.barred(ip, at(0)) == Some(Barred::ForGood);
    assert!(is_barred("2001:db8::1") && is_barred("2001:db8::ffff"));
    assert!(!is_barred("2001:db8:0:1::1"));
    door.ban_until("::ffff:203.0.113.1", at(100));
    assert_eq!(door.barred(IP, at(0)), Some(Barred::For(101)));
    door.pardon("2001:db8::7");
    assert!(!is_barred("2001:db8::1"));
    let probe = |ip| door.count_probe(ip, &LIMITS, at(0));
    let probes = ["2001:db8::1", "2001:db8::2", "2001:db8::3"].map(probe);
    assert_eq!(probes, [None, None, Some(3)]);
}
