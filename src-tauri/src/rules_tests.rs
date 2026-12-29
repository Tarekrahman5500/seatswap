use super::*;
use crate::model::{Usage, Window};

const NOW: u64 = 1_000;

fn window(used: f64, resets_at: u64) -> Option<Window> {
    Some(Window {
        used_percentage: used,
        resets_at,
    })
}

fn account(id: &str, five: f64, seven: f64) -> AccountState {
    AccountState {
        id: id.into(),
        usage: Usage {
            five_hour: window(five, 5_000),
            seven_day: window(seven, 9_000),
        },
        ..Default::default()
    }
}

fn run(accounts: &[AccountState], settings: &Settings, left_favourite: bool) -> Decision {
    decide(RuleInput {
        accounts,
        active: "a",
        settings,
        left_favourite,
        now: NOW,
    })
}

fn switch(id: &str) -> Decision {
    Decision::Switch(id.into())
}

fn favourite(id: &str) -> Settings {
    Settings {
        favourite: Some(id.into()),
        ..Default::default()
    }
}

#[test]
fn below_threshold_stays() {
    let accounts = [account("a", 94.9, 10.0), account("b", 0.0, 0.0)];
    assert_eq!(run(&accounts, &Settings::default(), false), Decision::Stay);
}

#[test]
fn either_window_triggers() {
    for active in [account("a", 95.0, 10.0), account("a", 10.0, 95.0)] {
        let accounts = [active, account("b", 0.0, 0.0)];
        assert_eq!(run(&accounts, &Settings::default(), false), switch("b"));
    }
}

#[test]
fn favourite_first_then_list_order() {
    let accounts = [
        account("a", 99.0, 0.0),
        account("b", 0.0, 0.0),
        account("c", 0.0, 0.0),
    ];
    assert_eq!(run(&accounts, &favourite("c"), false), switch("c"));
    assert_eq!(run(&accounts, &Settings::default(), false), switch("b"));
}

#[test]
fn past_reset_counts_as_free() {
    let mut parked = account("b", 0.0, 0.0);
    parked.usage.five_hour = window(100.0, NOW - 1);
    let accounts = [account("a", 99.0, 0.0), parked];
    assert_eq!(run(&accounts, &Settings::default(), false), switch("b"));
}

#[test]
fn needs_login_is_skipped() {
    let mut broken = account("b", 0.0, 0.0);
    broken.needs_login = true;
    let accounts = [account("a", 99.0, 0.0), broken, account("c", 0.0, 0.0)];
    assert_eq!(run(&accounts, &favourite("b"), false), switch("c"));
}

#[test]
fn exhausted_until_triggers_and_excludes() {
    let mut active = account("a", 80.0, 0.0);
    active.exhausted_until = Some(NOW + 100);
    let mut full = account("b", 0.0, 0.0);
    full.exhausted_until = Some(NOW + 100);
    let unknown = AccountState {
        id: "c".into(),
        ..Default::default()
    };
    assert_eq!(
        run(&[active, full, unknown], &Settings::default(), false),
        switch("c")
    );
}

#[test]
fn all_full_reports_earliest_reset() {
    let mut b = account("b", 99.0, 99.0); // usable again only when both windows reset
    b.usage.five_hour = window(99.0, 2_000);
    let accounts = [account("a", 99.0, 0.0), b];
    let got = run(&accounts, &Settings::default(), false);
    assert_eq!(
        got,
        Decision::AllFull {
            earliest_reset: Some(5_000)
        }
    );
}

#[test]
fn returns_to_favourite_only_if_app_left_it() {
    let accounts = [account("a", 10.0, 0.0), account("b", 0.0, 0.0)];
    assert_eq!(run(&accounts, &favourite("b"), true), switch("b"));
    assert_eq!(run(&accounts, &favourite("b"), false), Decision::Stay);
}

#[test]
fn auto_switch_off_stays() {
    let accounts = [account("a", 99.0, 0.0), account("b", 0.0, 0.0)];
    let settings = Settings {
        auto_switch: false,
        ..Default::default()
    };
    assert_eq!(run(&accounts, &settings, false), Decision::Stay);
}
