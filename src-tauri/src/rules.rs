use crate::model::{AccountState, Settings};

#[derive(Debug, PartialEq)]
pub enum Decision {
    Stay,
    Switch(String),
    AllFull { earliest_reset: Option<u64> },
}

pub struct RuleInput<'a> {
    pub accounts: &'a [AccountState],
    pub active: &'a str,
    pub settings: &'a Settings,
    /// True only when the app itself switched away from the favourite.
    pub left_favourite: bool,
    pub now: u64,
}

pub fn decide(input: RuleInput) -> Decision {
    let RuleInput {
        accounts,
        active,
        settings,
        left_favourite,
        now,
    } = input;
    let current = accounts.iter().find(|a| a.id == active);
    let (true, Some(current)) = (settings.auto_switch, current) else {
        return Decision::Stay;
    };
    let usable = |a: &AccountState| usable_at(a, settings.threshold, now) <= now && !a.needs_login;
    let favourite = accounts
        .iter()
        .find(|a| settings.favourite.as_ref() == Some(&a.id))
        .filter(|a| a.id != active && usable(a));
    match favourite {
        Some(f) if left_favourite => return Decision::Switch(f.id.clone()),
        _ if usable(current) => return Decision::Stay,
        _ => {}
    }
    let next = favourite.or_else(|| accounts.iter().find(|a| a.id != active && usable(a)));
    match next {
        Some(a) => Decision::Switch(a.id.clone()),
        None => Decision::AllFull {
            earliest_reset: accounts
                .iter()
                .filter(|a| !a.needs_login)
                .map(|a| usable_at(a, settings.threshold, now))
                .min(),
        },
    }
}

/// When the account has room again; `now` or earlier means it has room already.
fn usable_at(account: &AccountState, threshold: f64, now: u64) -> u64 {
    [&account.usage.five_hour, &account.usage.seven_day]
        .into_iter()
        .flatten()
        .filter(|w| w.used_percentage >= threshold)
        .map(|w| w.resets_at)
        .chain(account.exhausted_until)
        .max()
        .unwrap_or(now)
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod rules_tests;
