use super::*;
use crate::model::Window;

fn usage(five: (f64, u64), seven: (f64, u64)) -> Usage {
    let window = |(used_percentage, resets_at)| {
        Some(Window {
            used_percentage,
            resets_at,
        })
    };
    Usage {
        five_hour: window(five),
        seven_day: window(seven),
    }
}

fn report(session: &str, usage: Usage, at: u64) -> Report {
    Report {
        session_id: session.into(),
        usage,
        at,
    }
}

fn old() -> Usage {
    usage((96.0, 100), (50.0, 900))
}

#[test]
fn accepts_before_any_switch() {
    let mut t = Tracker::default();
    assert_eq!(t.accept(&report("s", old(), 1)), Some(old()));
}

#[test]
fn idle_session_repeating_old_numbers_is_ignored() {
    let mut t = Tracker::default();
    // The idle session's numbers are older than the account's latest ones.
    let idle = usage((60.0, 90), (40.0, 900));
    t.accept(&report("idle", idle.clone(), 1));
    t.switched(&old());
    assert_eq!(t.accept(&report("idle", idle, 601)), None);
}

#[test]
fn changed_report_from_old_session_is_accepted() {
    let mut t = Tracker::default();
    t.accept(&report("s", old(), 1));
    t.switched(&old());
    let new = usage((3.0, 200), (10.0, 800));
    assert_eq!(t.accept(&report("s", new.clone(), 2)), Some(new));
}

#[test]
fn both_windows_resets_matching_previous_is_ignored() {
    let mut t = Tracker::default();
    t.switched(&old());
    let later = usage((99.0, 100), (51.0, 900));
    assert_eq!(t.accept(&report("s", later, 2)), None);
}

#[test]
fn one_matching_reset_is_accepted() {
    let mut t = Tracker::default();
    t.switched(&old());
    let new = usage((1.0, 100), (4.0, 700));
    assert_eq!(t.accept(&report("s", new.clone(), 2)), Some(new));
}

#[test]
fn new_session_is_accepted() {
    let mut t = Tracker::default();
    t.accept(&report("s", old(), 1));
    t.switched(&old());
    let new = usage((0.0, 300), (4.0, 700));
    assert_eq!(t.accept(&report("fresh", new.clone(), 2)), Some(new));
}
