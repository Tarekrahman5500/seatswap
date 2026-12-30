use super::*;
use crate::model::{Usage, Window};
use crate::modules::accounts::vault::vault_tests::{Fake, record};
use crate::modules::switching::switch::switch_tests::{FakeStore, vault};

type TestEngine = Engine<FakeStore, Fake>;

/// Accounts a, b, c; a is logged in.
fn engine() -> TestEngine {
    let records = [
        record("a", "fake-a"),
        record("b", "fake-b"),
        record("c", "fake-c"),
    ];
    let store = FakeStore::logged_in(&records[0]);
    Engine::new(store, vault(&records), State::default()).unwrap()
}

fn report(session: &str, used: f64, reset: u64, at: u64) -> Report {
    let window = |resets_at| {
        Some(Window {
            used_percentage: used,
            resets_at,
        })
    };
    let usage = Usage {
        five_hour: window(reset),
        seven_day: window(reset + 1),
    };
    Report {
        session_id: session.into(),
        usage,
        at,
    }
}

fn event(kind: EventKind, at: u64) -> Event {
    Event {
        session_id: "s".into(),
        kind,
        at,
    }
}

fn switched(to: &str) -> Effect {
    Effect::Switched { to: to.into() }
}

#[test]
fn report_over_threshold_switches_once() {
    let mut e = engine();
    assert_eq!(
        e.on_report(&report("s", 96.0, 50_000, 10), 10),
        [switched("b")]
    );
    assert_eq!(e.on_report(&report("s", 96.0, 50_000, 20), 20), []);
    assert_eq!(e.tick(30), []);
    assert_eq!(e.active, "b");
}

#[test]
fn report_and_rate_limit_together_switch_once() {
    let mut e = engine();
    e.on_report(&report("s", 100.0, 50_000, 10), 10);
    // Switched already, but the session did stop: ask once to continue.
    let got = e.on_event(&event(EventKind::RateLimit, 10), 10);
    assert_eq!(got, [Effect::TypeContinue { at: 75 }]);
    assert_eq!(e.on_event(&event(EventKind::RateLimit, 11), 11), []);
    assert_eq!(e.active, "b");
}

#[test]
fn rate_limit_asks_to_continue_after_65s() {
    let mut e = engine();
    let got = e.on_event(&event(EventKind::RateLimit, 100), 100);
    assert_eq!(got, [switched("b"), Effect::TypeContinue { at: 165 }]);
}

#[test]
fn rate_limit_at_80_percent_still_switches() {
    let mut e = engine();
    e.on_report(&report("s", 80.0, 50_000, 10), 10);
    let got = e.on_event(&event(EventKind::RateLimit, 20), 20);
    assert_eq!(got[0], switched("b"));
    assert_eq!(e.state.accounts[0].exhausted_until, Some(20 + 5 * 3600));
}

#[test]
fn event_30s_after_switch_does_not_mark_new_account() {
    let mut e = engine();
    e.on_event(&event(EventKind::RateLimit, 100), 100);
    assert_eq!(e.on_event(&event(EventKind::RateLimit, 130), 130), []);
    assert_eq!(e.on_event(&event(EventKind::AuthFailed, 130), 130), []);
    let b = &e.state.accounts[1];
    assert_eq!((b.needs_login, b.exhausted_until), (false, None));
}

#[test]
fn auth_failure_marks_needs_login_and_moves_on() {
    let mut e = engine();
    let got = e.on_event(&event(EventKind::AuthFailed, 100), 100);
    assert_eq!(got, [Effect::NeedsLogin("a".into()), switched("b")]);
    assert!(e.state.accounts[0].needs_login);
    e.sync(Some("a")).unwrap();
    assert!(!e.state.accounts[0].needs_login);
}

#[test]
fn manual_switch_is_not_reverted() {
    let mut e = engine();
    e.state.settings.favourite = Some("a".into());
    assert_eq!(e.switch_manual("c", 10), [switched("c")]);
    assert_eq!(e.tick(500), []);
    assert_eq!(e.active, "c");
}

#[test]
fn returns_to_favourite_after_its_reset() {
    let mut e = engine();
    e.state.settings.favourite = Some("a".into());
    e.on_report(&report("s", 99.0, 1_000, 10), 10);
    assert_eq!(e.active, "b");
    assert_eq!(e.tick(2_000), [switched("a")]);
}

#[test]
fn unknown_active_asks_to_import_once() {
    let mut e = engine();
    let stranger = record("z", "fake-z");
    e.store = FakeStore::logged_in(&stranger);
    assert_eq!(e.tick(10), [Effect::ImportActive]);
    assert_eq!(e.tick(12), []);
    assert_eq!(e.active, "z");
}

#[test]
fn manual_slash_login_resets_attribution() {
    let mut e = engine();
    let a_report = report("s", 40.0, 50_000, 10);
    e.on_report(&a_report, 10);
    e.store = FakeStore::logged_in(&record("c", "fake-c"));
    e.tick(20);
    // The same numbers again are account a's, not c's.
    e.on_report(&Report { at: 30, ..a_report }, 30);
    assert_eq!(e.active, "c");
    assert_eq!(e.state.accounts[2].usage, Usage::default());
}

#[test]
fn all_full_is_reported_once() {
    let mut e = engine();
    for a in &mut e.state.accounts {
        a.exhausted_until = Some(9_000);
    }
    assert_eq!(
        e.tick(10),
        [Effect::AllFull {
            earliest_reset: Some(9_000)
        }]
    );
    assert_eq!(e.tick(12), []);
}

#[test]
fn relogin_of_active_account_reaches_claude_and_survives_a_switch() {
    let mut e = engine();
    e.vault.save(&record("a", "fresh")).unwrap(); // what a new sign-in stores
    e.sync(Some("a")).unwrap();
    assert_eq!(
        e.store.oauth.borrow().as_ref().unwrap()["accessToken"],
        "fresh"
    );
    e.switch_manual("b", 10);
    assert_eq!(
        e.vault.load("a").unwrap().unwrap().oauth["accessToken"],
        "fresh"
    );
}

#[test]
fn choosing_the_active_account_keeps_tracking_its_usage() {
    let mut e = engine();
    e.on_report(&report("s", 40.0, 50_000, 10), 10);
    assert_eq!(e.switch_manual("a", 20), []);
    assert_eq!(
        e.on_report(&report("s", 96.0, 50_000, 30), 30),
        [switched("b")]
    );
}

#[test]
fn rotated_token_is_saved_without_a_switch() {
    let mut e = engine();
    e.store
        .oauth
        .borrow_mut()
        .replace(record("a", "rotated").oauth);
    e.tick(100);
    assert_eq!(
        e.vault.load("a").unwrap().unwrap().oauth["accessToken"],
        "rotated"
    );
}

#[test]
fn another_accounts_numbers_are_ignored_after_a_restart() {
    let mut e = engine();
    e.on_report(&report("s", 96.0, 50_000, 10), 10);
    let state = e.state.clone();
    let mut again = Engine::new(e.store, e.vault, state).unwrap();
    assert_eq!(again.on_report(&report("idle", 96.0, 50_000, 500), 500), []);
    assert_eq!(again.active, "b");
}

#[test]
fn manual_login_clears_needs_login_and_ignores_old_events() {
    let mut e = engine();
    e.state.accounts[2].needs_login = true;
    e.store = FakeStore::logged_in(&record("c", "fake-c"));
    assert_eq!(e.tick(100), []);
    assert_eq!(e.on_event(&event(EventKind::AuthFailed, 110), 110), []);
    assert!(!e.state.accounts[2].needs_login);
}

#[test]
fn unreadable_record_does_not_stop_the_app() {
    let e = engine();
    e.vault
        .0
        .0
        .borrow_mut()
        .insert("b".into(), "garbage".into());
    let again = Engine::new(e.store, e.vault, e.state.clone()).unwrap();
    assert_eq!(again.state.accounts.len(), 3);
    assert!(again.state.accounts[1].needs_login);
}

#[test]
fn alternating_problems_are_each_reported_once() {
    let mut e = engine();
    let full = || Effect::AllFull {
        earliest_reset: None,
    };
    assert!(e.once(full()).is_some());
    assert!(e.once(Effect::ImportActive).is_some());
    assert!(e.once(full()).is_none());
    assert!(e.once(Effect::ImportActive).is_none());
}

#[test]
fn a_login_changed_while_the_app_was_off_is_not_undone() {
    let mut e = engine();
    e.state.settings.favourite = Some("a".into());
    e.on_report(&report("s", 99.0, 1_000, 10), 10); // app moves a -> b
    assert!(e.state.left_favourite);
    let records = e.vault.load("c").unwrap().unwrap();
    let state = e.state.clone();
    let mut again = Engine::new(FakeStore::logged_in(&records), e.vault, state).unwrap();
    assert_eq!(again.tick(2_000), []);
    assert_eq!(again.active, "c");
}

/// b is at 96% and the user picks it anyway.
fn picked_a_nearly_full_account() -> TestEngine {
    let mut e = engine();
    e.state.accounts[1].usage = report("s", 96.0, 50_000, 0).usage;
    assert_eq!(e.switch_manual("b", 10), [switched("b")]);
    e
}

#[test]
fn a_nearly_full_account_picked_by_hand_stays() {
    let mut e = picked_a_nearly_full_account();
    assert_eq!(e.tick(500), []);
    assert_eq!(e.on_report(&report("s", 97.0, 50_000, 600), 600), []);
    assert_eq!(e.active, "b");
}

#[test]
fn a_picked_account_is_left_once_it_is_really_full() {
    let mut e = picked_a_nearly_full_account();
    assert_eq!(
        e.on_report(&report("s", 100.0, 50_000, 600), 600),
        [switched("a")]
    );
    let mut e = picked_a_nearly_full_account();
    assert_eq!(
        e.on_event(&event(EventKind::RateLimit, 600), 600)[0],
        switched("a")
    );
}

#[test]
fn automatic_switching_returns_after_the_picked_account_resets() {
    let mut e = picked_a_nearly_full_account();
    e.tick(60_000); // its windows have reset
    let got = e.on_report(&report("s", 96.0, 90_000, 60_010), 60_010);
    assert_eq!(got, [switched("a")]);
}

#[test]
fn a_nearly_full_account_logged_in_by_hand_stays() {
    let mut e = engine();
    e.state.accounts[2].usage = report("s", 96.0, 50_000, 0).usage;
    e.store = FakeStore::logged_in(&record("c", "fake-c"));
    assert_eq!(e.tick(100), []);
    assert_eq!(e.active, "c");
}

#[test]
fn every_account_full_never_switches_back_and_forth() {
    let full = Some(Window {
        used_percentage: 100.0,
        resets_at: 90_000,
    });
    let five_hour = Usage {
        five_hour: full.clone(),
        seven_day: None,
    };
    let weekly = Usage {
        five_hour: None,
        seven_day: full,
    };
    for usage in [five_hour, weekly] {
        let mut e = engine();
        for a in &mut e.state.accounts {
            a.usage = usage.clone();
        }
        let effects: Vec<Effect> = (0..1_000).flat_map(|i| e.tick(10 + 2 * i)).collect();
        assert_eq!(
            effects,
            [Effect::AllFull {
                earliest_reset: Some(90_000)
            }]
        );
        assert_eq!(e.active, "a");
    }
}
